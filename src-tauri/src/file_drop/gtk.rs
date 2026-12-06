// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::cell::RefCell;

use ::gtk::{gdk, gdk::DragAction, glib, glib::translate::*, prelude::*};
use tauri::{Emitter, WebviewWindow};

use super::{DragPayload, DragPosition, DropOperation};
use crate::utils::local_path_from_uri;

const REPLAYED_MOTION: i8 = 2;

#[derive(Default)]
struct Drag {
    context: Option<gdk::DragContext>,
    position: (i32, i32),
    motion: Option<gdk::Event>,
    paths: Option<Vec<String>>,
    feedback: Feedback,
    id: u32,
}

#[derive(Default)]
struct Feedback(Option<(DragAction, DragAction)>);

impl Feedback {
    fn update(
        &mut self,
        preferred: DragAction,
        allowed: DragAction,
        compositor: Option<DragAction>,
    ) {
        let selected = self
            .0
            .filter(|(previous, _)| *previous == preferred)
            .and_then(|(_, selected)| {
                compositor.or_else(|| allowed.contains(selected).then_some(selected))
            })
            .unwrap_or(preferred);
        self.0 = Some((preferred, selected));
    }

    fn operation(&self) -> Option<DropOperation> {
        self.0.and_then(|(_, selected)| drop_operation(selected))
    }
}

thread_local! {
    static DRAG: RefCell<Drag> = RefCell::new(Drag::default());
}

fn preferred_action(
    allowed: DragAction,
    modifiers: Option<gdk::ModifierType>,
    same_volume: bool,
) -> DragAction {
    let default = if same_volume && allowed.contains(DragAction::MOVE) {
        DragAction::MOVE
    } else {
        DragAction::COPY
    };
    let Some(keys) = modifiers else {
        // GTK sources can restrict the offer to the modifier's action.
        return [
            default,
            DragAction::MOVE,
            DragAction::COPY,
            DragAction::LINK,
        ]
        .into_iter()
        .find(|action| allowed.contains(*action))
        .unwrap_or_else(DragAction::empty);
    };
    let requested = match (
        keys.contains(gdk::ModifierType::CONTROL_MASK),
        keys.contains(gdk::ModifierType::SHIFT_MASK),
    ) {
        (true, true) => DragAction::LINK,
        (true, false) => DragAction::COPY,
        (false, true) => DragAction::MOVE,
        (false, false) => default,
    };
    requested & allowed
}

fn drop_operation(action: DragAction) -> Option<DropOperation> {
    match action {
        DragAction::COPY => Some(DropOperation::Copy),
        DragAction::MOVE => Some(DropOperation::Move),
        DragAction::LINK => Some(DropOperation::Link),
        _ => None,
    }
}

fn update_status(
    view: &impl IsA<::gtk::Widget>,
    context: &gdk::DragContext,
    drag: &mut Drag,
    time: u32,
    native_motion: bool,
) {
    let allowed = context.actions();
    let modifiers = view.window().and_then(|window| {
        (window.display().type_().name() == "GdkX11Display")
            .then(|| window.device_position(&context.device()).3)
    });
    let action = preferred_action(
        allowed,
        modifiers,
        super::is_same_volume_target(drag.position()),
    );
    // Wayland reports the compositor's selection separately from the requested action.
    let selected = context.selected_action();
    let compositor = (native_motion
        && context.protocol() == gdk::DragProtocol::Wayland
        && !action.is_empty()
        && action != DragAction::LINK
        && allowed.contains(selected)
        && drop_operation(selected).is_some())
    .then_some(selected);
    drag.feedback.update(action, allowed, compositor);
    context.drag_status(action, time);
}

fn is_replayed_motion(event: &gdk::Event) -> bool {
    let raw: *const gdk::ffi::GdkEvent = event.to_glib_none().0;
    unsafe { (*raw).any.send_event == REPLAYED_MOTION }
}

impl Drag {
    fn position(&self) -> DragPosition {
        let (x, y) = self.position;
        DragPosition {
            x: x.into(),
            y: y.into(),
        }
    }

    fn replay_motion(&mut self) {
        if let Some(event) = &mut self.motion {
            // Wayland commits drag_status after dispatching a GDK event.
            let raw: *mut gdk::ffi::GdkEvent = event.to_glib_none_mut().0;
            unsafe { (*raw).any.send_event = REPLAYED_MOTION };
            event.put();
        }
    }
}

pub(super) fn refresh_target(id: u32) {
    DRAG.with_borrow_mut(|drag| {
        if drag.id == id && drag.paths.as_ref().is_some_and(|paths| !paths.is_empty()) {
            drag.replay_motion();
        }
    });
}

fn emit_drag(window: &WebviewWindow, event: &str, drag: &Drag, paths: Option<Vec<String>>) {
    let _ = window.emit_to(
        window.label(),
        event,
        DragPayload {
            position: drag.position(),
            paths,
            operation: drag.feedback.operation(),
            drag_id: drag.id,
            gtk_widget_coordinates: true,
        },
    );
}

pub(crate) fn setup(window: &WebviewWindow) {
    let window = window.clone();
    let _ = window.clone().with_webview(move |webview| {
        let view = webview.inner();
        let uri_list = gdk::Atom::intern("text/uri-list");

        // WebKit already registers a drop destination with text, HTML and URI targets.
        let motion_window = window.clone();
        view.connect_drag_motion(move |view, context, x, y, time| {
            if !context.list_targets().contains(&uri_list) {
                return false;
            }

            let event = ::gtk::current_event();
            let replay = event.as_ref().is_some_and(is_replayed_motion);
            let mut request_paths = false;
            let handled = DRAG.with_borrow_mut(|drag| {
                if drag.context.as_ref() != Some(context) {
                    if replay {
                        return false;
                    }
                    super::reset_target();
                    *drag = Drag {
                        context: Some(context.clone()),
                        id: super::native_drag_id(),
                        ..Default::default()
                    };
                    request_paths = true;
                }
                if !replay {
                    drag.position = (x, y);
                    drag.motion = event;
                }
                match drag.paths.as_deref() {
                    Some([]) => false,
                    Some(_) => {
                        update_status(view, context, drag, time, !replay);
                        emit_drag(&motion_window, "tauri://drag-over", drag, None);
                        true
                    }
                    None => {
                        context.drag_status(DragAction::empty(), time);
                        true
                    }
                }
            });
            if request_paths {
                view.drag_get_data(context, &uri_list, time);
            }
            handled
        });

        let drop_window = window.clone();
        view.connect_drag_drop(move |view, context, x, y, time| {
            DRAG.with_borrow_mut(|drag| {
                if drag.context.as_ref() != Some(context)
                    || drag.paths.as_ref().is_none_or(Vec::is_empty)
                {
                    return false;
                }
                drag.position = (x, y);
                update_status(view, context, drag, time, false);
                let operation = drag.feedback.operation();
                if operation.is_some() {
                    let paths = drag.paths.take();
                    emit_drag(&drop_window, "tauri://drag-drop", drag, paths);
                } else {
                    let _ = drop_window.emit_to(drop_window.label(), "tauri://drag-leave", ());
                }
                // Vela's file job owns the move. A Wayland move acknowledgement
                // would let the source delete originals before that job completes.
                context.drag_finish(
                    matches!(operation, Some(DropOperation::Copy | DropOperation::Link)),
                    false,
                    time,
                );
                *drag = Drag::default();
                super::reset_target();
                true
            })
        });

        let data_window = window.clone();
        view.connect_drag_data_received(move |view, context, _, _, selection, _, time| {
            DRAG.with_borrow_mut(|drag| {
                if drag.context.as_ref() != Some(context)
                    || drag.paths.is_some()
                    || selection.target() != uri_list
                {
                    return;
                }

                // Consume our probe reply. WebKit handles its own requests for other drags.
                view.stop_signal_emission_by_name("drag-data-received");
                let paths = selection
                    .uris()
                    .iter()
                    .filter_map(|uri| local_path_from_uri(uri.as_str()))
                    .collect::<Vec<_>>();

                if paths.is_empty() {
                    context.drag_status(DragAction::empty(), time);
                    drag.replay_motion();
                } else {
                    update_status(view, context, drag, time, false);
                    emit_drag(
                        &data_window,
                        "tauri://drag-enter",
                        drag,
                        Some(paths.clone()),
                    );
                }
                drag.paths = Some(paths);
            });
        });

        view.connect_drag_leave(move |_, context, _| {
            let id = DRAG
                .with_borrow(|drag| (drag.context.as_ref() == Some(context)).then_some(drag.id));
            let Some(id) = id else { return };
            let window = window.clone();
            // GTK emits leave just before drop as well as on a real exit.
            glib::idle_add_local_once(move || {
                DRAG.with_borrow_mut(|drag| {
                    if drag.id == id {
                        *drag = Drag::default();
                        super::reset_target();
                        let _ = window.emit_to(window.label(), "tauri://drag-leave", ());
                    }
                });
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use gdk::ModifierType as Keys;

    #[test]
    fn wayland_accepts_the_actions_the_source_offers() {
        assert_eq!(
            preferred_action(DragAction::MOVE, None, false),
            DragAction::MOVE
        );
        assert_eq!(
            preferred_action(DragAction::LINK, None, true),
            DragAction::LINK
        );
        assert_eq!(
            preferred_action(DragAction::MOVE | DragAction::LINK, None, false),
            DragAction::MOVE
        );
        assert_eq!(
            preferred_action(DragAction::empty(), None, false),
            DragAction::empty()
        );
    }

    #[test]
    fn drop_recalculates_x11_modifiers_and_target_volume() {
        let allowed = DragAction::COPY | DragAction::MOVE | DragAction::LINK;
        let mut feedback = Feedback::default();
        feedback.update(
            preferred_action(allowed, Some(Keys::empty()), false),
            allowed,
            None,
        );
        assert!(matches!(feedback.operation(), Some(DropOperation::Copy)));
        feedback.update(
            preferred_action(allowed, Some(Keys::empty()), true),
            allowed,
            None,
        );
        assert!(matches!(feedback.operation(), Some(DropOperation::Move)));
        feedback.update(
            preferred_action(allowed, Some(Keys::CONTROL_MASK), true),
            allowed,
            None,
        );
        assert!(matches!(feedback.operation(), Some(DropOperation::Copy)));
        feedback.update(
            preferred_action(allowed, Some(Keys::CONTROL_MASK | Keys::SHIFT_MASK), true),
            allowed,
            None,
        );
        assert!(matches!(feedback.operation(), Some(DropOperation::Link)));
    }

    #[test]
    fn wayland_volume_refresh_drops_with_the_new_action_before_compositor_reply() {
        let mut feedback = Feedback::default();
        let allowed = DragAction::COPY | DragAction::MOVE;
        feedback.update(DragAction::COPY, allowed, Some(DragAction::COPY));
        feedback.update(DragAction::MOVE, allowed, None);
        feedback.update(DragAction::MOVE, allowed, None);
        assert!(matches!(feedback.operation(), Some(DropOperation::Move)));
        feedback.update(DragAction::MOVE, allowed, Some(DragAction::COPY));
        assert!(matches!(feedback.operation(), Some(DropOperation::Copy)));
        feedback.update(DragAction::MOVE, DragAction::MOVE, None);
        assert!(matches!(feedback.operation(), Some(DropOperation::Move)));
    }
}
