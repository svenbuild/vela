// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::cell::Cell;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use windows::core::{implement, w};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, POINTL};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{IDataObject, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GHND};
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop, CF_HDROP,
    CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::{MK_CONTROL, MK_SHIFT, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::EnumChildWindows;

use crate::file_drop::{DragPayload, DragPosition, DropOperation};
use crate::virtual_files;

#[derive(Serialize, Clone)]
struct VirtualFilesDragEnterPayload {
    count: usize,
}

#[derive(Serialize, Clone)]
struct VirtualFilesDropFailedPayload {
    error: String,
}

#[derive(Serialize, Clone)]
struct UrlDropPayload {
    urls: Vec<String>,
    position: DragPosition,
}

fn to_client_position(hwnd: HWND, pt: &POINTL) -> DragPosition {
    let mut point = POINT { x: pt.x, y: pt.y };
    let _ = unsafe { ScreenToClient(hwnd, &mut point) };
    DragPosition {
        x: point.x as f64,
        y: point.y as f64,
    }
}

unsafe fn extract_file_paths(data_obj: &IDataObject) -> Vec<String> {
    let format = virtual_files::data_format(CF_HDROP.0, -1, TYMED_HGLOBAL.0 as u32);

    match unsafe { data_obj.GetData(&format) } {
        Ok(mut medium) => {
            let hdrop = HDROP(unsafe { medium.u.hGlobal.0 } as _);
            let item_count = unsafe { DragQueryFileW(hdrop, 0xFFFFFFFF, None) };
            let mut paths = Vec::new();

            for index in 0..item_count {
                let char_count = unsafe { DragQueryFileW(hdrop, index, None) } as usize;
                let mut buffer = vec![0u16; char_count + 1];
                unsafe { DragQueryFileW(hdrop, index, Some(&mut buffer)) };
                let path: PathBuf = OsString::from_wide(&buffer[0..char_count]).into();
                paths.push(path.to_string_lossy().to_string());
            }

            unsafe { ReleaseStgMedium(&mut medium) };

            paths
        }
        Err(_) => Vec::new(),
    }
}

unsafe fn extract_urls(data_obj: &IDataObject) -> Vec<String> {
    let mut urls = Vec::new();

    let format = virtual_files::data_format(CF_UNICODETEXT.0, -1, TYMED_HGLOBAL.0 as u32);

    if let Ok(mut medium) = unsafe { data_obj.GetData(&format) } {
        let hglobal = unsafe { medium.u.hGlobal };
        let ptr = unsafe { GlobalLock(hglobal) };

        if !ptr.is_null() {
            let wide_ptr = ptr as *const u16;
            let mut len = 0;

            unsafe {
                while *wide_ptr.add(len) != 0 {
                    len += 1;
                }
            }

            let slice = unsafe { std::slice::from_raw_parts(wide_ptr, len) };
            let text = String::from_utf16_lossy(slice);
            let _ = unsafe { GlobalUnlock(hglobal) };

            for line in text.lines() {
                let trimmed = line.trim();

                if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                    urls.push(trimmed.to_string());
                }
            }
        }

        unsafe { ReleaseStgMedium(&mut medium) };
    }

    urls
}

fn drop_effect(
    allowed: DROPEFFECT,
    keys: MODIFIERKEYS_FLAGS,
    has_files: bool,
    same_volume: bool,
) -> DROPEFFECT {
    let ctrl = keys.contains(MK_CONTROL);
    let shift = keys.contains(MK_SHIFT);
    let preferred = match (has_files, ctrl, shift) {
        (false, _, _) | (true, true, false) => DROPEFFECT_COPY,
        (true, true, true) => DROPEFFECT_LINK,
        (true, false, true) => DROPEFFECT_MOVE,
        (true, false, false) if same_volume && allowed.contains(DROPEFFECT_MOVE) => DROPEFFECT_MOVE,
        (true, false, false) => DROPEFFECT_COPY,
    };
    preferred & allowed
}

fn operation(effect: DROPEFFECT) -> Option<DropOperation> {
    match effect {
        DROPEFFECT_COPY => Some(DropOperation::Copy),
        DROPEFFECT_MOVE => Some(DropOperation::Move),
        DROPEFFECT_LINK => Some(DropOperation::Link),
        _ => None,
    }
}

unsafe fn report_target_managed_move(data_obj: &IDataObject) {
    let format = RegisterClipboardFormatW(w!("Performed DropEffect"));
    if format == 0 {
        return;
    }
    let Ok(memory) = GlobalAlloc(GHND, std::mem::size_of::<DROPEFFECT>()) else {
        return;
    };
    let mut medium = STGMEDIUM {
        tymed: TYMED_HGLOBAL.0 as u32,
        u: STGMEDIUM_0 { hGlobal: memory },
        pUnkForRelease: std::mem::ManuallyDrop::new(None),
    };
    let locked = GlobalLock(memory).cast::<DROPEFFECT>();
    if !locked.is_null() {
        locked.write(DROPEFFECT_NONE);
        let _ = GlobalUnlock(memory);
        let format = virtual_files::data_format(format as u16, -1, TYMED_HGLOBAL.0 as u32);
        let _ = data_obj.SetData(&format, &medium, false);
    }
    ReleaseStgMedium(&mut medium);
}

#[implement(IDropTarget)]
struct UrlAwareDropTarget {
    hwnd: HWND,
    window: WebviewWindow,
    last_effect: Cell<DROPEFFECT>,
    has_file_paths: Cell<bool>,
    is_valid_drag: Cell<bool>,
    is_virtual_files_drag: Cell<bool>,
}

impl UrlAwareDropTarget {
    fn new(hwnd: HWND, window: WebviewWindow) -> Self {
        Self {
            hwnd,
            window,
            last_effect: Cell::new(DROPEFFECT_NONE),
            has_file_paths: Cell::new(false),
            is_valid_drag: Cell::new(false),
            is_virtual_files_drag: Cell::new(false),
        }
    }

    fn emit_event(&self, name: &str, payload: impl Serialize + Clone) {
        let _ = self.window.emit_to(self.window.label(), name, payload);
    }

    fn effect(
        &self,
        allowed: DROPEFFECT,
        keys: MODIFIERKEYS_FLAGS,
        position: DragPosition,
    ) -> DROPEFFECT {
        let same_volume = crate::file_drop::same_volume_target(position).is_some();
        drop_effect(allowed, keys, self.has_file_paths.get(), same_volume)
    }
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for UrlAwareDropTarget_Impl {
    fn DragEnter(
        &self,
        pDataObj: Option<&IDataObject>,
        grfKeyState: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdwEffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        crate::file_drop::reset_target();
        self.is_valid_drag.set(false);
        self.is_virtual_files_drag.set(false);
        self.has_file_paths.set(false);
        self.last_effect.set(DROPEFFECT_NONE);
        let Some(data_obj) = pDataObj else {
            unsafe { *pdwEffect = DROPEFFECT_NONE };
            return Ok(());
        };

        let position = to_client_position(self.hwnd, pt);
        let paths = unsafe { extract_file_paths(data_obj) };
        let urls = unsafe { extract_urls(data_obj) };
        let virtual_file_count = if paths.is_empty() && urls.is_empty() {
            unsafe { virtual_files::count_virtual_files(data_obj) }
        } else {
            0
        };
        let is_valid = !paths.is_empty() || !urls.is_empty() || virtual_file_count > 0;
        self.is_valid_drag.set(is_valid);
        self.is_virtual_files_drag.set(virtual_file_count > 0);
        self.has_file_paths.set(!paths.is_empty());
        unsafe {
            *pdwEffect = if is_valid {
                self.effect(*pdwEffect, grfKeyState, position)
            } else {
                DROPEFFECT_NONE
            };
        }
        self.last_effect.set(unsafe { *pdwEffect });
        if !is_valid {
            return Ok(());
        }

        self.emit_event(
            "app://virtual-files-drag-enter",
            VirtualFilesDragEnterPayload {
                count: virtual_file_count,
            },
        );
        self.emit_event(
            "tauri://drag-enter",
            DragPayload {
                paths: Some(paths),
                position,
                operation: operation(unsafe { *pdwEffect }),
                drag_id: crate::file_drop::native_drag_id(),
                move_target_path: None,
            },
        );
        if !urls.is_empty() {
            self.emit_event("app://url-drag-enter", UrlDropPayload { urls, position });
        }
        Ok(())
    }

    fn DragOver(
        &self,
        grfKeyState: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdwEffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        if self.is_valid_drag.get() {
            let position = to_client_position(self.hwnd, pt);
            unsafe { *pdwEffect = self.effect(*pdwEffect, grfKeyState, position) };
            self.last_effect.set(unsafe { *pdwEffect });
            self.emit_event(
                "tauri://drag-over",
                DragPayload {
                    paths: None,
                    position,
                    operation: operation(unsafe { *pdwEffect }),
                    drag_id: crate::file_drop::native_drag_id(),
                    move_target_path: None,
                },
            );
        } else {
            unsafe { *pdwEffect = DROPEFFECT_NONE };
        }
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        crate::file_drop::reset_target();
        if self.is_valid_drag.replace(false) {
            self.emit_event("tauri://drag-leave", ());
        }
        Ok(())
    }

    fn Drop(
        &self,
        pDataObj: Option<&IDataObject>,
        grfKeyState: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdwEffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let allowed = unsafe { *pdwEffect };
        unsafe { *pdwEffect = DROPEFFECT_NONE };
        if !self.is_valid_drag.replace(false) {
            return Ok(());
        }
        let Some(data_obj) = pDataObj else {
            return Ok(());
        };

        let position = to_client_position(self.hwnd, pt);
        let target = crate::file_drop::same_volume_target(position);
        let requested_effect = drop_effect(
            allowed,
            grfKeyState,
            self.has_file_paths.get(),
            target.is_some(),
        );
        let shift_move = grfKeyState.contains(MK_SHIFT);
        let requested_effect = if requested_effect == DROPEFFECT_MOVE
            && !shift_move
            && self.last_effect.get() != DROPEFFECT_MOVE
        {
            self.last_effect.get() & DROPEFFECT_COPY & allowed
        } else {
            requested_effect
        };
        let move_target_path =
            target.filter(|_| requested_effect == DROPEFFECT_MOVE && !shift_move);
        let drag_id = crate::file_drop::native_drag_id();
        crate::file_drop::reset_target();
        let Some(drop_operation) = operation(requested_effect) else {
            self.emit_event("tauri://drag-leave", ());
            return Ok(());
        };

        let is_virtual = self.is_virtual_files_drag.get();
        let paths = if is_virtual {
            match unsafe { virtual_files::stage_virtual_files(data_obj) } {
                Ok(paths) => paths,
                Err(error) => {
                    log::error!("Failed to read dropped virtual files: {error}");
                    self.emit_event(
                        "app://virtual-files-drop-failed",
                        VirtualFilesDropFailedPayload { error },
                    );
                    Vec::new()
                }
            }
        } else {
            unsafe { extract_file_paths(data_obj) }
        };
        let urls = if is_virtual {
            Vec::new()
        } else {
            unsafe { extract_urls(data_obj) }
        };

        if !paths.is_empty() || !urls.is_empty() {
            unsafe {
                if requested_effect == DROPEFFECT_MOVE {
                    // The asynchronous file job moves the files itself. Keep the source from deleting them.
                    report_target_managed_move(data_obj);
                } else {
                    *pdwEffect = requested_effect;
                }
            }
        }

        self.emit_event(
            "tauri://drag-drop",
            DragPayload {
                paths: Some(paths),
                position,
                operation: Some(drop_operation),
                move_target_path,
                drag_id,
            },
        );
        if !urls.is_empty() {
            self.emit_event("app://url-drop", UrlDropPayload { urls, position });
        }
        Ok(())
    }
}

unsafe fn replace_drop_handlers(container_hwnd: HWND, window: &WebviewWindow) {
    unsafe extern "system" fn enum_callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let window = &*(lparam.0 as *const WebviewWindow);
        let target: IDropTarget = UrlAwareDropTarget::new(hwnd, window.clone()).into();

        let _ = RevokeDragDrop(hwnd);
        let _ = RegisterDragDrop(hwnd, &target);

        true.into()
    }

    let _ = EnumChildWindows(
        container_hwnd,
        Some(enum_callback),
        LPARAM(window as *const _ as isize),
    );
}

pub fn setup(app_handle: &AppHandle) {
    if let Some(window) = app_handle.get_webview_window("main") {
        setup_window(&window);
    }
}

pub(crate) fn setup_window(window: &WebviewWindow) {
    let target_window = window.clone();
    let _ = window.with_webview(move |webview| unsafe {
        let controller = webview.controller();
        let mut parent_ptr: *mut std::ffi::c_void = ptr::null_mut();

        if controller
            .ParentWindow((&mut parent_ptr) as *mut _ as *mut _)
            .is_ok()
            && !parent_ptr.is_null()
        {
            replace_drop_handlers(HWND(parent_ptr), &target_window);
        }
    });
}
