// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

mod app_dirs;
mod app_updater;
mod archive;
mod background_sources;
mod cad_thumbnails;
mod clipboard_source;
mod clipboard_watcher;
mod copy_move_job;
#[cfg(any(target_os = "linux", windows))]
mod debounce;
mod default_file_manager;
mod delete_job;
mod diagnostics;
mod dir_reader;
mod dir_size;
mod dir_watcher;
mod drive_removal;
mod drive_watcher;
mod file_dialog;
mod file_drop;
mod file_io;
mod file_operations;
mod folder_compare;
mod folder_compare_copy;
mod folder_search;
#[cfg(target_os = "linux")]
mod freedesktop_thumbnails;
mod fylvo;
mod glyph_state;
mod image_thumbnails;
mod lan_share;
mod link_operations;
#[cfg(all(test, target_os = "linux"))]
mod linux_bench;
mod main_window;
mod main_window_state;
#[cfg(target_os = "linux")]
mod media_preview_server;
mod media_registry;
mod open_with;
#[cfg(test)]
mod perf_bench;
mod process_runner;
mod raw_image_preview;
mod sandbox;
mod shell_blocklist;
mod startup_storage_bootstrap;
mod system_clipboard;
mod system_icons;
mod system_integration;
mod system_tray;
mod terminal;
#[cfg(target_os = "linux")]
mod thumbnailer_home;
#[cfg(any(windows, test))]
mod trash_retry;
mod tree_walk;
#[cfg(windows)]
mod url_drop;
mod user_storage_files_config;
pub mod utils;
#[cfg(windows)]
mod virtual_files;
mod webview_compositing;
#[cfg(windows)]
mod webview_memory;
#[cfg(target_os = "linux")]
mod webview_recovery;
mod windows_installation;
#[cfg(windows)]
mod windows_notifications;
#[cfg(windows)]
mod windows_office_preview;
#[cfg(windows)]
mod windows_pdf_thumbnail;
#[cfg(windows)]
mod windows_print_view_webview;
#[cfg(windows)]
mod windows_shell_thumbnail;

use serde::Serialize;
use tauri::{Emitter, Manager};

/// Shown name. The Linux product name is the package name `vela-file-manager`.
pub(crate) const APP_NAME: &str = "Vela";
const VELA_AUTOSTART_CLI_FLAG: &str = "--vela-autostart";
const AUXILIARY_WINDOW_RELEASE_EVENT: &str = "auxiliary-window:release";
const PRINT_VIEW_NATIVE_CLOSE_REQUESTED_EVENT: &str = "print-view:native-close-requested";
pub(crate) const MAIN_WINDOW_CLOSE_REQUESTED_EVENT: &str = "main-window:close-requested";

/// All WebView2 webviews share one browser process and must be created with the same arguments.
/// They are set once, on the main window in `tauri.conf.json`. `--disable-gpu-rasterization`
/// rasterizes on the CPU: the GPU process grew by about 200 MB after the Gallery and kept it,
/// while scrolling stays as smooth. WebKitGTK ignores them.
/// The first two are wry's defaults (`webview2/mod.rs`); compare them after a wry update.
pub(crate) fn webview_browser_args<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Option<String> {
    app.config()
        .app
        .windows
        .iter()
        .find(|window| window.label == "main")
        .and_then(|window| window.additional_browser_args.clone())
}

/// Quick View and Print are built from their `tauri.conf.json` entries with the arguments of the
/// main window; the JavaScript window API cannot pass browser arguments.
#[tauri::command]
async fn create_auxiliary_window(
    app: tauri::AppHandle,
    label: String,
    generation: u32,
) -> Result<(), String> {
    let mut config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == label && (label == "quick-view" || label == "print-view"))
        .cloned()
        .ok_or_else(|| format!("Unknown auxiliary window: {label}"))?;
    if let tauri::WebviewUrl::App(path) = &config.url {
        config.url = tauri::WebviewUrl::App(
            format!("{}?aux-generation={generation}", path.display()).into(),
        );
    }
    config.additional_browser_args = webview_browser_args(&app);
    tauri::WebviewWindowBuilder::from_config(&app, &config)
        .and_then(|builder| builder.build())
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn handle_auxiliary_window_close_requested(window: &tauri::Window, api: &tauri::CloseRequestApi) {
    let label = window.label();

    if label != "print-view" && label != "quick-view" {
        return;
    }

    api.prevent_close();

    if label == "print-view" {
        let _ = window.emit_to("print-view", PRINT_VIEW_NATIVE_CLOSE_REQUESTED_EVENT, ());
    }

    let _ = window.hide();
    let _ = window.emit_to(
        "main",
        AUXILIARY_WINDOW_RELEASE_EVENT,
        serde_json::json!({ "label": label }),
    );
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct LaunchContext {
    args: Vec<String>,
    cwd: Option<String>,
    executable_dir: Option<String>,
    had_absorbed_shell_paths: bool,
    had_delegated_shell_paths: bool,
}

#[cfg(windows)]
fn is_shell_namespace_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    path.starts_with("::{") || lower.starts_with("shell:")
}

#[cfg(windows)]
fn is_vela_absorbed_shell_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "::{20d04fe0-3aea-1069-a2d8-08002b30309d}"
            | "shell:mycomputerfolder"
            | "shell:::{20d04fe0-3aea-1069-a2d8-08002b30309d}"
    )
}

#[cfg(windows)]
fn open_in_native_explorer(path: &str) {
    let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
}

#[cfg(windows)]
struct ShellFilterResult {
    filtered_args: Vec<String>,
    had_absorbed_paths: bool,
    delegated_paths: Vec<String>,
}

#[cfg(windows)]
impl ShellFilterResult {
    fn had_delegated_paths(&self) -> bool {
        !self.delegated_paths.is_empty()
    }
}

#[cfg(windows)]
fn filter_shell_namespace_args(args: Vec<String>) -> ShellFilterResult {
    let mut filtered = Vec::with_capacity(args.len());
    let mut had_absorbed_paths = false;
    let mut delegated_paths = Vec::new();

    for (index, arg) in args.into_iter().enumerate() {
        if index == 0 {
            filtered.push(arg);
            continue;
        }

        if is_shell_namespace_path(&arg) {
            if is_vela_absorbed_shell_path(&arg) {
                had_absorbed_paths = true;
            } else {
                delegated_paths.push(arg);
            }
            continue;
        }

        filtered.push(arg);
    }

    ShellFilterResult {
        filtered_args: filtered,
        had_absorbed_paths,
        delegated_paths,
    }
}

#[cfg(windows)]
fn delegate_shell_namespace_paths(paths: &[String]) {
    for path in paths {
        open_in_native_explorer(path);
    }
}

fn is_file_dialog_window(label: &str) -> bool {
    #[cfg(any(windows, target_os = "linux"))]
    {
        file_dialog::is_file_dialog_window(label)
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = label;
        false
    }
}

fn launched_from_autostart(args: &[String]) -> bool {
    args.iter().any(|arg| arg == VELA_AUTOSTART_CLI_FLAG)
}

#[cfg(any(windows, target_os = "linux"))]
fn launched_for_file_dialog(args: &[String]) -> bool {
    args.iter().any(|arg| arg == file_dialog::LAUNCH_FLAG)
}

fn build_launch_context(
    args: Vec<String>,
    cwd: Option<String>,
    had_absorbed_shell_paths: bool,
    had_delegated_shell_paths: bool,
) -> LaunchContext {
    let executable_dir = std::env::current_exe().ok().and_then(|path| {
        path.parent()
            .map(|parent| parent.to_string_lossy().into_owned())
    });

    let resolved_cwd = cwd.or_else(|| {
        std::env::current_dir()
            .ok()
            .map(|path| path.to_string_lossy().into_owned())
    });

    #[cfg(target_os = "linux")]
    let args = {
        let mut args = args;
        system_integration::decode_cli_paths(&mut args);
        args
    };

    LaunchContext {
        args,
        cwd: resolved_cwd,
        executable_dir,
        had_absorbed_shell_paths,
        had_delegated_shell_paths,
    }
}

#[tauri::command]
fn configure_webview_hide_pdf_more_settings(window: tauri::WebviewWindow) {
    #[cfg(windows)]
    {
        match window.label() {
            "print-view" | "quick-view" => {
                windows_print_view_webview::hide_pdf_more_settings_toolbar(&window);
            }
            _ => {}
        }
    }

    #[cfg(not(windows))]
    {
        let _ = window;
    }
}

/// Paths a later launch asked to open while Vela was running without its main window (started
/// for a file dialog). The main window opens them once it has loaded.
static MAIN_WINDOW_LAUNCH_CONTEXT: std::sync::Mutex<Option<LaunchContext>> =
    std::sync::Mutex::new(None);

const SAFE_MODE_FLAG: &str = "--safe-mode";
const SAFE_MODE_EVENT: &str = "safe-mode";

/// Set when a later launch asked for safe mode while Vela was already running.
static SAFE_MODE_REQUESTED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Started with `--safe-mode`: the window opens without the custom CSS of the Appearance settings.
#[tauri::command]
fn is_safe_mode() -> bool {
    SAFE_MODE_REQUESTED.load(std::sync::atomic::Ordering::Relaxed)
        || std::env::args().any(|arg| arg == SAFE_MODE_FLAG)
}

/// `vela --safe-mode` while Vela runs: turn custom CSS off in every open window for this session.
fn forward_safe_mode(app: &tauri::AppHandle, argv: &[String]) {
    if argv.iter().any(|arg| arg == SAFE_MODE_FLAG) {
        SAFE_MODE_REQUESTED.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = app.emit(SAFE_MODE_EVENT, ());
    }
}

/// Paths for further windows, kept until the window's page asks for them.
static SECONDARY_WINDOW_LAUNCH_CONTEXTS: std::sync::Mutex<
    std::collections::BTreeMap<String, LaunchContext>,
> = std::sync::Mutex::new(std::collections::BTreeMap::new());

fn secondary_launch_contexts(
) -> std::sync::MutexGuard<'static, std::collections::BTreeMap<String, LaunchContext>> {
    SECONDARY_WINDOW_LAUNCH_CONTEXTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Opens a further full window for a later launch, with the paths it asked for.
fn open_secondary_window(app: &tauri::AppHandle, launch_context: LaunchContext) {
    let label = main_window::next_secondary_label();
    secondary_launch_contexts().insert(label.clone(), launch_context);
    let app = app.clone();
    // Building a webview from the second-instance handler on the main thread deadlocks on Windows
    std::thread::spawn(move || match main_window::create_secondary(&app, &label) {
        Ok(window) => {
            let _ = app.run_on_main_thread(move || {
                #[cfg(target_os = "linux")]
                file_drop::gtk::setup(&window);
                #[cfg(windows)]
                {
                    url_drop::setup_window(&window);
                    main_window_state::apply_startup_webview_background(&window);
                }
                let _ = window.show();
                let _ = window.set_focus();
            });
        }
        Err(error) => {
            secondary_launch_contexts().remove(&label);
            log::error!("Failed to open a further window: {error}");
        }
    });
}

/// "Open in new window" of a folder; works also while later launches open no further window.
#[tauri::command]
fn open_new_window(app: tauri::AppHandle, path: String) {
    // Like a launch: the page skips the first argument, the program itself.
    let launch_context = build_launch_context(vec![String::new(), path], None, false, false);
    open_secondary_window(&app, launch_context);
}

/// A later launch opens a further window when the setting allows it and the main window is
/// on screen; with the main window hidden in the tray, the launch shows it as before.
fn wants_secondary_window(app: &tauri::AppHandle) -> bool {
    main_window::allows_multiple_windows()
        && app
            .get_webview_window(main_window::LABEL)
            .is_some_and(|window| window.is_visible().unwrap_or(false))
}

/// Hands the paths of a later launch to the main window, or keeps them until it has loaded.
fn send_launch_context(app: &tauri::AppHandle, launch_context: LaunchContext) {
    if app.get_webview_window(main_window::LABEL).is_some() {
        let _ = app.emit_to(main_window::LABEL, "app-launch-args", launch_context);
    } else {
        *MAIN_WINDOW_LAUNCH_CONTEXT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(launch_context);
    }
}

#[tauri::command]
fn get_launch_context(window: tauri::WebviewWindow) -> LaunchContext {
    if main_window::is_secondary(window.label()) {
        return secondary_launch_contexts()
            .remove(window.label())
            .unwrap_or_else(|| build_launch_context(vec![], None, false, false));
    }
    let deferred_launch_context = MAIN_WINDOW_LAUNCH_CONTEXT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    if let Some(launch_context) = deferred_launch_context {
        return launch_context;
    }
    #[cfg(windows)]
    {
        let raw_args: Vec<String> = std::env::args()
            .filter(|arg| arg != file_dialog::LAUNCH_FLAG)
            .collect();
        let filter_result = filter_shell_namespace_args(raw_args);
        let had_delegated_shell_paths = filter_result.had_delegated_paths();
        build_launch_context(
            filter_result.filtered_args,
            None,
            filter_result.had_absorbed_paths,
            had_delegated_shell_paths,
        )
    }
    #[cfg(not(windows))]
    {
        let args = std::env::args()
            .filter(|arg| arg != file_dialog::LAUNCH_FLAG)
            .collect();
        build_launch_context(args, None, false, false)
    }
}

fn handle_second_instance(app: &tauri::AppHandle, argv: Vec<String>, cwd: String) {
    forward_safe_mode(app, &argv);

    #[cfg(windows)]
    {
        // The dialog DLL started a second copy while this one was still opening its pipe.
        if launched_for_file_dialog(&argv) {
            return;
        }

        let filter_result = filter_shell_namespace_args(argv);
        delegate_shell_namespace_paths(&filter_result.delegated_paths);
        let has_filesystem_paths = filter_result.filtered_args.len() > 1;
        let should_focus = has_filesystem_paths
            || filter_result.had_absorbed_paths
            || !filter_result.had_delegated_paths();

        if should_focus && wants_secondary_window(app) {
            let had_delegated_shell_paths = filter_result.had_delegated_paths();
            let launch_context = build_launch_context(
                filter_result.filtered_args,
                Some(cwd),
                filter_result.had_absorbed_paths,
                had_delegated_shell_paths,
            );
            open_secondary_window(app, launch_context);
            return;
        }

        if has_filesystem_paths {
            let had_delegated_shell_paths = filter_result.had_delegated_paths();
            let launch_context = build_launch_context(
                filter_result.filtered_args,
                Some(cwd),
                filter_result.had_absorbed_paths,
                had_delegated_shell_paths,
            );
            send_launch_context(app, launch_context);
        }

        if should_focus {
            system_tray::focus_main_window(app);
        }
    }

    #[cfg(not(windows))]
    {
        // The bus started a second copy for a dialog while this one was still claiming the name.
        #[cfg(target_os = "linux")]
        if launched_for_file_dialog(&argv) {
            file_dialog::handle_second_instance(app);
            return;
        }
        let launch_context = build_launch_context(argv, Some(cwd), false, false);
        if wants_secondary_window(app) {
            open_secondary_window(app, launch_context);
            return;
        }
        send_launch_context(app, launch_context);
        system_tray::focus_main_window(app);
    }
}

#[tauri::command]
async fn init_global_shortcuts(window: tauri::WebviewWindow) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Global shortcuts belong to the main window".to_string());
    }

    let app = window.app_handle().clone();
    let (send, receive) = tokio::sync::oneshot::channel();
    window
        .run_on_main_thread(move || {
            let result = if app
                .try_state::<tauri_plugin_global_shortcut::GlobalShortcut<tauri::Wry>>()
                .is_some()
            {
                Ok(())
            } else {
                app.plugin(tauri_plugin_global_shortcut::Builder::new().build())
                    .map_err(|error| error.to_string())
            };
            let _ = send.send(result);
        })
        .map_err(|error| error.to_string())?;

    receive.await.map_err(|error| error.to_string())?
}

/// reqwest panics when it builds a client before a TLS crypto provider is installed.
pub(crate) fn install_tls_crypto_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

use diagnostics::{track_commands, track_setup};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(windows)]
    {
        let args: Vec<String> = std::env::args().collect();
        if args.get(1).map(String::as_str) == Some(diagnostics::WRITE_DUMP_FLAG) {
            std::process::exit(diagnostics::run_dump_helper(&args[2..]));
        }
        if args.get(1).map(String::as_str) == Some(open_with::SHELL_HELPER_FLAG) {
            std::process::exit(open_with::run_shell_helper());
        }
    }
    install_tls_crypto_provider();
    #[cfg(target_os = "linux")]
    if media_registry::run_if_requested() {
        return;
    }
    #[cfg(target_os = "linux")]
    if system_integration::skip_unconfigured_activation()
        || file_dialog::skip_unconfigured_activation()
    {
        return;
    }

    app_dirs::prepare_isolated_environment();
    let mut context = tauri::generate_context!();
    app_dirs::apply_portable_mode(&mut context);
    diagnostics::early_start();
    #[cfg(windows)]
    main_window_state::apply_startup_background(&mut context);
    #[cfg(target_os = "linux")]
    for window in &mut context.config_mut().app.windows {
        if window.label == "main" {
            window.drag_drop_enabled = false;
        }
    }
    #[cfg(any(windows, target_os = "linux"))]
    if launched_for_file_dialog(&std::env::args().collect::<Vec<_>>()) {
        main_window::defer_creation(&mut context);
        #[cfg(target_os = "linux")]
        file_dialog::claim_before_startup();
    }

    let mut window_state_plugin = tauri_plugin_window_state::Builder::default()
        .with_state_flags(main_window_state::state_flags())
        .with_denylist(&["quick-view"])
        .with_filter(|label| !is_file_dialog_window(label) && !main_window::is_secondary(label))
        .skip_initial_state("main");
    if let Some(window_state_file) = app_dirs::window_state_file_override() {
        window_state_plugin = window_state_plugin.with_filename(window_state_file);
    }

    let mut builder = tauri::Builder::default()
        .manage(startup_storage_bootstrap::StartupStorageBootstrapState::default());
    // An isolated e2e instance must not hand its launch over to (or focus) an
    // installed Vela that is already running with the real data.
    if !app_dirs::is_isolated() {
        builder = builder.plugin(tauri_plugin_single_instance::init(handle_second_instance));
    }
    if !app_dirs::is_portable() {
        builder = builder.plugin(
            tauri_plugin_autostart::Builder::new()
                .app_name(APP_NAME)
                .args([VELA_AUTOSTART_CLI_FLAG])
                .build(),
        );
    }

    builder
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(window_state_plugin.build())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_system_fonts::init())
        .plugin(tauri_plugin_drag::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(dir_reader::ConnectionRequests::default())
        .manage(dir_reader::GalleryScans::default())
        .invoke_handler(track_commands(tauri::generate_handler![
            diagnostics::diagnostics_log,
            app_dirs::get_app_dirs,
            configure_webview_hide_pdf_more_settings,
            create_auxiliary_window,
            get_launch_context,
            open_new_window,
            main_window::set_allow_multiple_windows,
            main_window::keep_secondary_window_open,
            is_safe_mode,
            main_window_state::set_startup_background,
            startup_storage_bootstrap::get_startup_storage_bootstrap,
            startup_storage_bootstrap::load_projects,
            startup_storage_bootstrap::save_projects,
            default_file_manager::default_file_manager_available,
            file_dialog::file_dialog_integration_status,
            file_dialog::set_file_dialog_integration,
            file_dialog::file_dialog_prelaunch,
            file_dialog::file_dialog_get_session,
            file_dialog::file_dialog_show_window,
            file_dialog::file_dialog_answer,
            default_file_manager::is_default_file_manager,
            default_file_manager::set_default_file_manager,
            app_updater::check_for_updates,
            app_updater::download_release_installer,
            #[cfg(windows)]
            app_updater::install_windows_update,
            #[cfg(windows)]
            app_updater::windows_update_blocker,
            #[cfg(windows)]
            app_updater::discard_pending_update,
            #[cfg(windows)]
            app_updater::set_quick_view_edits,
            app_updater::restart_app,
            app_updater::app_updates_managed_externally,
            webview_compositing::webview_compositing_disabled,
            system_tray::update_tray_shortcut,
            system_tray::quit,
            system_tray::hide_main_window,
            init_global_shortcuts,
            dir_reader::read_dir,
            dir_reader::prepare_gallery_scan,
            dir_reader::cancel_gallery_scan,
            dir_reader::read_gallery_folder,
            dir_reader::read_dir_with_timeout,
            dir_reader::get_dir_entry_with_timeout,
            dir_reader::get_link_metadata_batch,
            dir_reader::get_dir_item_counts_batch,
            dir_reader::get_outdated_dir_entries,
            dir_reader::check_readable_dir,
            dir_reader::resolve_windows_directory_shortcut,
            dir_reader::resolve_windows_local_file_shortcut,
            dir_reader::get_system_drives,
            drive_watcher::watch_drives,
            drive_watcher::unwatch_drives,
            dir_reader::path_exists,
            dir_reader::paths_exist,
            dir_reader::get_dir_entries_with_timeout,
            dir_reader::path_exists_with_timeout,
            dir_reader::probe_favorite_path,
            file_drop::get_file_drag_volumes,
            file_drop::set_native_file_drop_target,
            dir_reader::paths_are_directories,
            dir_reader::get_mountable_devices,
            dir_reader::mount_drive,
            dir_reader::disconnect_drive,
            dir_reader::mount_network_share,
            dir_reader::register_network_connection,
            dir_reader::finish_network_connection,
            dir_reader::cancel_network_connection,
            #[cfg(target_os = "linux")]
            dir_reader::get_nfs_locations,
            #[cfg(target_os = "linux")]
            dir_reader::mount_nfs_location,
            dir_size::prepare_dir_size,
            dir_size::cancel_dir_size_request,
            dir_size::get_dir_size,
            dir_size::get_dir_sizes_batch,
            dir_size::get_dir_size_progress,
            dir_size::get_active_calculations,
            dir_size::invalidate_dir_size_cache,
            dir_size::remap_dir_size_cache,
            dir_size::clear_dir_size_cache,
            dir_size::cancel_dir_size,
            dir_size::pin_dir_sizes,
            dir_size::unpin_dir_sizes,
            file_operations::check_conflicts,
            file_operations::copy_items,
            folder_compare_copy::prepare_folder_compare_copy,
            file_operations::ensure_directory,
            file_operations::rename_item,
            file_operations::delete_items,
            file_operations::create_item,
            link_operations::create_links,
            archive::jobs::start_archive_job,
            archive::jobs::cancel_archive_job,
            archive::jobs::check_extract_conflicts,
            archive::encoding::check_archive,
            archive::format::extract_folder_name,
            archive::browse::prepare_paths_for_opening,
            archive::browse::can_browse_archive,
            copy_move_job::start_copy_move_job,
            copy_move_job::cancel_copy_move_job,
            copy_move_job::pause_copy_move_job,
            file_operations::get_path_fingerprints,
            file_operations::get_path_identities,
            delete_job::recycle_bin_unavailable_paths,
            delete_job::restore_trashed_items,
            delete_job::start_delete_job,
            delete_job::cancel_delete_job,
            folder_compare::start_folder_compare,
            folder_compare::cancel_folder_compare,
            folder_search::start_folder_search,
            folder_search::cancel_folder_search,
            folder_search::set_folder_search_paused,
            image_thumbnails::cache_video_thumbnail,
            image_thumbnails::generate_image_thumbnail,
            image_thumbnails::warm_up_office_previews,
            image_thumbnails::generate_raw_image_view,
            image_thumbnails::get_cached_video_thumbnail,
            media_registry::prepare_video_decoding,
            open_with::get_associated_programs,
            open_with::open_with_program,
            open_with::open_with_default,
            open_with::open_native_open_with_dialog,
            open_with::get_shell_context_menu,
            open_with::invoke_shell_context_menu_item,
            open_with::get_modern_context_menu,
            open_with::invoke_modern_context_menu_item,
            open_with::open_native_properties,
            open_with::set_default_app_for_mime,
            open_with::get_installed_apps,
            open_with::get_association_key,
            system_integration::list_trash,
            #[cfg(any(target_os = "linux", windows))]
            system_integration::trash_document_generation,
            #[cfg(any(target_os = "linux", windows))]
            system_integration::start_trash_watcher,
            #[cfg(any(target_os = "linux", windows))]
            system_integration::stop_trash_watcher,
            system_integration::trash_item_count,
            system_integration::restore_trash_items,
            system_integration::purge_trash_items,
            dir_reader::get_drive_lists,
            system_integration::eject_drive,
            system_integration::get_file_properties,
            system_integration::get_properties_metadata,
            system_integration::set_file_permissions,
            system_integration::set_file_executable,
            #[cfg(target_os = "linux")]
            system_integration::file_manager_service_taken,
            #[cfg(target_os = "linux")]
            system_integration::take_file_manager_requests,
            system_clipboard::set_system_clipboard_files,
            system_clipboard::read_system_clipboard_files,
            system_clipboard::stage_system_clipboard_virtual_files,
            system_clipboard::discard_staged_virtual_files,
            system_clipboard::replace_system_clipboard_files_if,
            system_clipboard::read_system_clipboard_image_info,
            system_clipboard::save_system_clipboard_image_to_temp,
            system_clipboard::paste_saved_clipboard_image,
            clipboard_source::get_clipboard_source_context,
            #[cfg(any(target_os = "linux", windows))]
            clipboard_watcher::ensure_system_clipboard_watcher,
            system_icons::get_system_icon,
            fylvo::run_fylvo_action,
            terminal::get_available_terminals,
            terminal::get_terminal_icons,
            terminal::open_terminal,
            terminal::open_custom_terminal,
            terminal::validate_custom_terminal_program,
            dir_watcher::watch_directory,
            dir_watcher::unwatch_directory,
            glyph_state::get_glyph_state,
            file_io::read_text_preview,
            file_io::is_text_file,
            file_io::read_file_binary,
            file_io::write_file_binary,
            file_io::save_text_file,
            file_io::save_text_file_copy,
            file_io::get_platform_info,
            background_sources::download_url_to_path,
            background_sources::copy_files_to_backgrounds,
            lan_share::start_lan_share,
            lan_share::set_lan_share_options,
            lan_share::stop_lan_share,
            lan_share::stop_all_lan_shares,
            lan_share::get_lan_share_bytes_sent,
            lan_share::set_lan_share_mdns,
            #[cfg(target_os = "linux")]
            media_preview_server::get_media_preview_url,
        ]))
        .setup(track_setup(setup_handler))
        .on_page_load(|webview, payload| {
            diagnostics::page_load(webview.label(), payload.event(), payload.url().as_str());
            #[cfg(target_os = "linux")]
            webview_recovery::watch(webview);
            #[cfg(windows)]
            webview_memory::watch(webview);
            #[cfg(any(target_os = "linux", windows))]
            if payload.event() == tauri::webview::PageLoadEvent::Started {
                system_integration::start_trash_document(webview.window().label());
            }
        })
        .on_window_event(|window, event| {
            diagnostics::window_event(window.label(), event);
            if window.label() == main_window::LABEL
                && matches!(event, tauri::WindowEvent::Focused(true))
            {
                main_window::main_window_shown();
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    // The title bar button hides Vela to the tray without this event. On Windows
                    // it only comes from outside (taskbar, Alt+F4, taskkill): the page saves and
                    // quits, or hides while file operations still run. Further windows stay open,
                    // so then the main window only hides.
                    #[cfg(windows)]
                    if main_window::has_secondary_windows(window.app_handle()) {
                        main_window::hide_main_for_secondaries(window);
                    } else {
                        system_tray::request_close(
                            window.app_handle(),
                            system_tray::CloseAction::QuitOrHide,
                        );
                    }
                    #[cfg(not(windows))]
                    let _ = window.hide();
                    api.prevent_close();
                } else if main_window::is_secondary(window.label()) {
                    main_window::request_secondary_close(window);
                    api.prevent_close();
                } else if is_file_dialog_window(window.label()) {
                    #[cfg(any(windows, target_os = "linux"))]
                    file_dialog::handle_close_requested(window, api);
                } else {
                    handle_auxiliary_window_close_requested(window, api);
                }
            }
            if let tauri::WindowEvent::Destroyed = event {
                #[cfg(target_os = "linux")]
                webview_recovery::forget(window.label());
                window
                    .state::<dir_reader::ConnectionRequests>()
                    .cancel_window(window.label());
                dir_watcher::forget_closed_window(window.label());
                if main_window::is_secondary(window.label()) {
                    main_window::handle_secondary_destroyed(window.app_handle(), window.label());
                    // Only the closed window could show and stop its LAN shares.
                    tauri::async_runtime::spawn(lan_share::stop_closed_window_lan_shares(
                        window.label().to_owned(),
                    ));
                }
                // `forget_closed` can wait for a drive watch that is still starting.
                let app = window.app_handle().clone();
                let label = window.label().to_owned();
                tauri::async_runtime::spawn_blocking(move || {
                    drive_watcher::forget_closed(&app, &label);
                    #[cfg(any(target_os = "linux", windows))]
                    system_integration::forget_closed_trash_window(&app, &label);
                });
                #[cfg(windows)]
                if window.label() == "quick-view" {
                    app_updater::set_quick_view_edits(false);
                }
                if window.label() == "main" {
                    tokio::spawn(lan_share::stop_every_lan_share());
                }
            }
        })
        .on_menu_event(system_tray::handle_menu_event)
        .build(context)
        .expect("error while building tauri application")
        .run(|_app, event| {
            diagnostics::run_event(&event);
            if matches!(event, tauri::RunEvent::Exit) {
                archive::browse::end_session();
                #[cfg(windows)]
                app_updater::discard_pending_update();
                #[cfg(windows)]
                windows_notifications::stop();
                #[cfg(windows)]
                windows_office_preview::shutdown();
            }
        });
}

fn setup_handler(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "linux")]
    file_dialog::setup(app.handle());
    system_tray::setup_system_tray(app.handle())?;
    #[cfg(target_os = "linux")]
    system_integration::setup(app.handle());
    #[cfg(any(target_os = "linux", windows))]
    clipboard_watcher::ensure_clipboard_watcher(app.handle().clone());
    startup_storage_bootstrap::migrate_legacy_user_storage_filenames(app.handle());
    startup_storage_bootstrap::recover_user_storage_files(
        app.handle(),
        app.state::<startup_storage_bootstrap::StartupStorageBootstrapState>()
            .inner(),
    );
    startup_storage_bootstrap::migrate_legacy_virtual_paths(app.handle());
    // Repair can rewrite the user's real default-file-manager registry
    // integration, which lives outside the app folders, so isolated e2e runs skip it.
    #[cfg(windows)]
    if app_dirs::is_isolated() {
        log::info!("Isolated e2e data folder in use; skipping default file manager repair");
    } else if let Err(error) = default_file_manager::repair_default_file_manager(app.handle()) {
        eprintln!("Failed to repair default file manager integration: {error}");
    }
    #[cfg(windows)]
    file_dialog::setup(app.handle());
    startup_storage_bootstrap::start_preload(
        app.handle().clone(),
        app.state::<startup_storage_bootstrap::StartupStorageBootstrapState>()
            .inner()
            .clone(),
    );
    glyph_state::start_watcher(app.handle().clone());
    if let Ok(cache_dir) = app_dirs::resolve(app.handle(), app_dirs::AppDir::Cache) {
        archive::browse::start_session(&cache_dir);
    }
    // The search index of older versions; search now reads the disk live.
    if let Ok(data_dir) = app_dirs::app_data_dir(app.handle()) {
        std::thread::spawn(move || {
            let _ = std::fs::remove_dir_all(data_dir.join("global-search"));
        });
    }

    let raw_args: Vec<String> = std::env::args().collect();

    #[cfg(windows)]
    let should_hide_main_window_on_startup = {
        let filter_result = filter_shell_namespace_args(raw_args.clone());
        delegate_shell_namespace_paths(&filter_result.delegated_paths);
        url_drop::setup(app.handle());
        std::thread::spawn(virtual_files::remove_stale_staging_folders);

        let launched_only_with_delegated_paths = !filter_result.had_absorbed_paths
            && filter_result.had_delegated_paths()
            && filter_result.filtered_args.len() <= 1;

        launched_from_autostart(&raw_args) || launched_only_with_delegated_paths
    };

    #[cfg(not(windows))]
    let should_hide_main_window_on_startup = launched_from_autostart(&raw_args);

    if let Some(main_window) = app.get_webview_window("main") {
        #[cfg(target_os = "linux")]
        file_drop::gtk::setup(&main_window);
        main_window_state::restore_main_window_state(&main_window);
        #[cfg(windows)]
        main_window_state::apply_startup_webview_background(&main_window);

        if !should_hide_main_window_on_startup {
            let _ = main_window.show();
        }
    }

    #[cfg(feature = "devtools")]
    {
        use tauri::Manager;
        if let Some(window) = app.get_webview_window("main") {
            window.open_devtools();
        }
    }

    Ok(())
}
#[cfg(all(test, windows))]
mod tests {
    use super::filter_shell_namespace_args;

    #[test]
    fn delegated_shell_namespace_paths_are_removed_from_launch_args() {
        let result = filter_shell_namespace_args(vec![
            "vela.exe".to_string(),
            "shell:downloads".to_string(),
            "C:\\Users\\aleks\\Documents".to_string(),
        ]);

        assert_eq!(
            result.filtered_args,
            vec![
                "vela.exe".to_string(),
                "C:\\Users\\aleks\\Documents".to_string(),
            ]
        );
        assert_eq!(result.delegated_paths, vec!["shell:downloads".to_string()]);
        assert!(!result.had_absorbed_paths);
        assert!(result.had_delegated_paths());
    }

    #[test]
    fn absorbed_shell_namespace_paths_are_tracked_without_delegation() {
        let result = filter_shell_namespace_args(vec![
            "vela.exe".to_string(),
            "shell:MyComputerFolder".to_string(),
        ]);

        assert_eq!(result.filtered_args, vec!["vela.exe".to_string()]);
        assert!(result.delegated_paths.is_empty());
        assert!(result.had_absorbed_paths);
        assert!(!result.had_delegated_paths());
    }
}
