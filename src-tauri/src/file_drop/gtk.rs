// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::{cell::RefCell, rc::Rc};

use ::gtk::{gdk, glib, prelude::*, DestDefaults};
use tauri::{Emitter, WebviewWindow};

use super::{DragPayload, DragPosition, DropOperation};

#[derive(Default)]
struct Drag {
    context: Option<gdk::DragContext>,
    position: (i32, i32),
    paths: Option<Vec<String>>,
    drop_time: Option<u32>,
    id: u32,
}

fn selected_operation(context: &gdk::DragContext) -> Option<DropOperation> {
    match context.selected_action() {
        gdk::DragAction::COPY => Some(DropOperation::Copy),
        gdk::DragAction::MOVE => Some(DropOperation::Move),
        gdk::DragAction::LINK => Some(DropOperation::Link),
        _ => None,
    }
}

fn emit_drag(window: &WebviewWindow, event: &str, drag: &Drag, paths: Option<Vec<String>>) {
    let (x, y) = drag.position;
    let _ = window.emit_to(
        window.label(),
        event,
        DragPayload {
            position: DragPosition {
                x: x.into(),
                y: y.into(),
            },
            paths,
            operation: drag.context.as_ref().and_then(selected_operation),
            drag_id: drag.id,
        },
    );
}

fn finish_drop(window: &WebviewWindow, drag: &mut Drag) {
    let Some(time) = drag.drop_time else {
        return;
    };
    let Some(paths) = drag.paths.take() else {
        return;
    };
    if let Some(context) = &drag.context {
        let operation = selected_operation(context);
        let accepted = !paths.is_empty() && operation.is_some();
        if accepted {
            emit_drag(window, "tauri://drag-drop", drag, Some(paths));
        } else {
            let _ = window.emit_to(window.label(), "tauri://drag-leave", ());
        }
        // Wayland treats native move success as a request to delete the originals.
        // Vela's asynchronous job owns the entire move, including partial transfers.
        context.drag_finish(
            accepted && !matches!(operation, Some(DropOperation::Move)),
            false,
            time,
        );
    }
    *drag = Drag::default();
    super::reset_target();
}

pub(crate) fn setup(window: &WebviewWindow) {
    let window = window.clone();
    let _ = window.clone().with_webview(move |webview| {
        let view = webview.inner();
        let actions = gdk::DragAction::COPY | gdk::DragAction::MOVE | gdk::DragAction::LINK;
        view.drag_dest_set(DestDefaults::empty(), &[], actions);
        view.drag_dest_add_uri_targets();
        let state = Rc::new(RefCell::new(Drag::default()));

        let motion_state = state.clone();
        let motion_window = window.clone();
        view.connect_drag_motion(move |view, context, x, y, time| {
            let Some(target) = view.drag_dest_find_target(context, None) else {
                return false;
            };
            let mut drag = motion_state.borrow_mut();
            let entering = drag.context.as_ref() != Some(context);
            if entering {
                super::reset_target();
                *drag = Drag {
                    context: Some(context.clone()),
                    id: super::native_drag_id(),
                    ..Default::default()
                };
            }
            drag.position = (x, y);

            let allowed = context.actions() & actions;
            let position = DragPosition {
                x: x.into(),
                y: y.into(),
            };
            let default_action = if super::is_same_volume_target(position)
                && allowed.contains(gdk::DragAction::MOVE)
            {
                gdk::DragAction::MOVE
            } else {
                gdk::DragAction::COPY
            };
            let modifiers = view.window().and_then(|window| {
                (window.display().type_().name() == "GdkX11Display")
                    .then(|| window.device_position(&context.device()).3)
            });
            // On Wayland this is the preferred action. The compositor selects the
            // actual action, including any modifier override.
            let action = modifiers.map_or(default_action, |keys| {
                match (
                    keys.contains(gdk::ModifierType::CONTROL_MASK),
                    keys.contains(gdk::ModifierType::SHIFT_MASK),
                ) {
                    (true, true) => gdk::DragAction::LINK,
                    (true, false) => gdk::DragAction::COPY,
                    (false, true) => gdk::DragAction::MOVE,
                    (false, false) => default_action,
                }
            }) & allowed;
            context.drag_status(action, time);
            if entering {
                drop(drag);
                view.drag_get_data(context, &target, time);
            } else if drag.paths.is_some() {
                emit_drag(&motion_window, "tauri://drag-over", &drag, None);
            }
            true
        });

        let drop_state = state.clone();
        let drop_window = window.clone();
        view.connect_drag_drop(move |view, context, x, y, time| {
            let Some(target) = view.drag_dest_find_target(context, None) else {
                return false;
            };
            let mut drag = drop_state.borrow_mut();
            if drag.context.as_ref() != Some(context) {
                super::reset_target();
                *drag = Drag {
                    context: Some(context.clone()),
                    id: super::native_drag_id(),
                    position: (x, y),
                    drop_time: Some(time),
                    ..Default::default()
                };
                drop(drag);
                view.drag_get_data(context, &target, time);
            } else {
                drag.position = (x, y);
                drag.drop_time = Some(time);
                finish_drop(&drop_window, &mut drag);
            }
            true
        });

        let data_state = state.clone();
        let data_window = window.clone();
        view.connect_drag_data_received(move |view, context, _, _, selection, _, _| {
            let mut drag = data_state.borrow_mut();
            if drag.context.as_ref() != Some(context) {
                return;
            }
            view.stop_signal_emission_by_name("drag-data-received");
            let paths = selection
                .uris()
                .iter()
                .filter_map(|uri| {
                    let (path, host) = glib::filename_from_uri(uri.as_str()).ok()?;
                    if host.is_some_and(|host| !host.eq_ignore_ascii_case("localhost")) {
                        return None;
                    }
                    path.into_os_string().into_string().ok()
                })
                .collect::<Vec<_>>();
            if drag.drop_time.is_none() && !paths.is_empty() {
                emit_drag(
                    &data_window,
                    "tauri://drag-enter",
                    &drag,
                    Some(paths.clone()),
                );
            }
            drag.paths = Some(paths);
            finish_drop(&data_window, &mut drag);
        });

        view.connect_drag_leave(move |_, context, _| {
            let context = context.clone();
            let state = state.clone();
            let window = window.clone();
            // GTK emits leave immediately before drop as well as on a real exit.
            glib::idle_add_local_once(move || {
                let mut drag = state.borrow_mut();
                if drag.context.as_ref() == Some(&context) && drag.drop_time.is_none() {
                    *drag = Drag::default();
                    super::reset_target();
                    let _ = window.emit_to(window.label(), "tauri://drag-leave", ());
                }
            });
        });
    });
}
