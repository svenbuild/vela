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
    operation: Option<DropOperation>,
    id: u32,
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

fn action_at_target(
    view: &impl IsA<::gtk::Widget>,
    context: &gdk::DragContext,
    same_volume: bool,
) -> DragAction {
    let modifiers = view.window().and_then(|window| {
        (window.display().type_().name() == "GdkX11Display")
            .then(|| window.device_position(&context.device()).3)
    });
    preferred_action(context.actions(), modifiers, same_volume)
}

fn update_status(
    view: &impl IsA<::gtk::Widget>,
    context: &gdk::DragContext,
    drag: &mut Drag,
    time: u32,
) {
    let action = action_at_target(
        view,
        context,
        super::same_volume_target(drag.position()).is_some(),
    );
    drag.operation = drop_operation(action);
    context.drag_status(action, time);
}

fn should_acknowledge(action: DragAction, selected: DragAction) -> bool {
    action == selected && matches!(action, DragAction::COPY | DragAction::LINK)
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

fn emit_drag(
    window: &WebviewWindow,
    event: &str,
    drag: &Drag,
    paths: Option<Vec<String>>,
    move_target_path: Option<String>,
) {
    let _ = window.emit_to(
        window.label(),
        event,
        DragPayload {
            position: drag.position(),
            paths,
            operation: drag.operation,
            move_target_path,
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
                        update_status(view, context, drag, time);
                        emit_drag(&motion_window, "tauri://drag-over", drag, None, None);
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
                let selected = context.selected_action();
                let target = super::same_volume_target(drag.position());
                let action = action_at_target(view, context, target.is_some());
                drag.operation = drop_operation(action);
                if drag.operation.is_some() {
                    let paths = drag.paths.take();
                    let move_target_path = target.filter(|_| action == DragAction::MOVE);
                    emit_drag(
                        &drop_window,
                        "tauri://drag-drop",
                        drag,
                        paths,
                        move_target_path,
                    );
                } else {
                    let _ = drop_window.emit_to(drop_window.label(), "tauri://drag-leave", ());
                }
                // A Wayland MOVE acknowledgement lets the source delete the files.
                let acknowledge = should_acknowledge(action, selected);
                if acknowledge {
                    context.drag_status(action, time);
                }
                context.drag_finish(acknowledge, false, time);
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
                    update_status(view, context, drag, time);
                    emit_drag(
                        &data_window,
                        "tauri://drag-enter",
                        drag,
                        Some(paths.clone()),
                        None,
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
        for (keys, same_volume, expected) in [
            (Keys::empty(), false, DragAction::COPY),
            (Keys::empty(), true, DragAction::MOVE),
            (Keys::CONTROL_MASK, true, DragAction::COPY),
            (
                Keys::CONTROL_MASK | Keys::SHIFT_MASK,
                true,
                DragAction::LINK,
            ),
        ] {
            assert_eq!(preferred_action(allowed, Some(keys), same_volume), expected);
        }
    }

    #[test]
    fn wayland_late_move_reply_cannot_change_or_acknowledge_a_copy() {
        let allowed = DragAction::COPY | DragAction::MOVE;
        let selected = preferred_action(allowed, None, true);
        let action = preferred_action(allowed, None, false);

        assert_eq!(selected, DragAction::MOVE);
        assert!(matches!(drop_operation(action), Some(DropOperation::Copy)));
        assert!(!should_acknowledge(action, selected));
        assert!(!should_acknowledge(selected, selected));
        assert!(should_acknowledge(action, DragAction::COPY));
    }
}
