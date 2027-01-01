#![windows_subsystem = "windows"]

mod apply_request;
mod awake;
mod backgrounds;
mod boards;
mod canvas_preview;
mod check;
mod commands;
mod controllers;
mod controller_test;
mod copies;
mod effect_preview;
mod effects;
mod format;
mod videos;
mod glassdeckd;
mod host_half;
mod images;
mod key_actuations;
mod key_layers;
mod keyboard;
mod keyboard_update;
mod library;
mod library_error;
mod logged;
mod lsp;
mod mcp;
mod native;
mod options;
mod outbox;
mod picture;
mod preview;
mod projects;
mod quit;
mod resources;
mod revision;
mod script_errors;
mod script_log;
mod secrets;
mod settings;
mod sprites;
mod stills;
mod texts;
mod tray;
mod trial;
mod widget_layer;

use canvas_preview::{CanvasPreview, CanvasUpdate};
use copies::LibraryCopies;
use widget_layer::{WidgetLayer, WidgetLayerUpdate};
use videos::{Conversions, VideoUpdate};
use anyhow::anyhow;
use glassdeck_paths::{DataFolder, DataFolderError};
use glassdeckd::{Glassdeckd, GlassdeckdUpdate};
use logged::logged;
use native::native_libraries;
use effect_preview::{EffectPreview, EffectPreviewUpdate};
use preview::{Preview, PreviewUpdate};
use apply_request::{ApplyQuestion, OpenQuestion};
use quit::{Quit, QuitState};
use secrets::ChosenSecrets;
use settings::{OnClose, Settings};
#[cfg(any(debug_assertions, test))]
use specta_typescript::Typescript;
use std::sync::Arc;

use tauri::Manager;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
use windows::core::HSTRING;
use tauri_specta::{Builder, ErrorHandlingMode, Event as _, collect_commands, collect_events};

#[cfg(any(debug_assertions, test))]
const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../src/bindings.ts");

#[expect(clippy::too_many_lines, reason = "a list, with a line for each command and event")]
fn bindings() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            commands::app::settings,
            commands::app::save_settings,
            commands::app::quit_state,
            commands::app::quit_app,
            commands::app::keep_open,
            commands::app::open_apply_question,
            commands::app::press_in_apply_question,
            commands::theme::status,
            commands::theme::theme,
            commands::theme::streams,
            commands::theme::stream_snapshot,
            commands::theme::watch_stream,
            commands::theme::stop_watching,
            commands::theme::apply_theme,
            commands::theme::library_copies,
            commands::packages::list_widgets,
            commands::packages::create_widget,
            commands::key_layers::list_layers,
            commands::key_layers::create_layer,
            commands::key_layers::save_layer,
            commands::key_layers::import_layer,
            commands::key_layers::sub_layer_name_problem,
            commands::key_layers::list_key_sets,
            commands::key_layers::create_key_set,
            commands::key_layers::read_key_set,
            commands::key_layers::save_key_set,
            commands::key_layers::draw_pressed_key,
            commands::key_layers::draw_placed_key,
            commands::key_layers::draw_set_keys,
            commands::key_layers::key_set_options,
            commands::scripts::check_key_set,
            commands::key_layers::create_controller,
            commands::key_layers::read_layer_scripts,
            commands::key_layers::save_layer_scripts,
            commands::key_layers::read_controller,
            commands::key_layers::save_controller,
            commands::scripts::check_layer,
            commands::scripts::check_controller,
            commands::packages::duplicate_package,
            commands::packages::rename_package,
            commands::packages::delete_package,
            commands::packages::reveal_package,
            commands::backgrounds::list_backgrounds,
            commands::backgrounds::create_background,
            commands::backgrounds::canvas_template,
            commands::packages::preview_widget_layer,
            commands::packages::stop_widget_layer,
            commands::backgrounds::video_facts,
            commands::backgrounds::video_frame,
            commands::backgrounds::read_video,
            commands::backgrounds::set_video_preview,
            commands::backgrounds::read_image,
            commands::backgrounds::pick_image,
            commands::backgrounds::preview_image,
            commands::backgrounds::canvas_preview_failed,
            commands::backgrounds::replace_image,
            commands::backgrounds::replace_video,
            commands::backgrounds::video_conversions,
            commands::backgrounds::read_canvas,
            commands::backgrounds::save_canvas,
            commands::backgrounds::check_canvas,
            commands::backgrounds::preview_canvas,
            commands::backgrounds::canvas_options,
            commands::backgrounds::play_canvas,
            commands::backgrounds::restart_canvas,
            commands::backgrounds::press_canvas_key,
            commands::backgrounds::stop_canvas,
            commands::theme::panel_layout,
            commands::packages::export_package,
            commands::backgrounds::pick_video,
            commands::packages::import_widget,
            commands::packages::read_widget,
            commands::packages::save_widget,
            commands::effects::list_effects,
            commands::effects::create_effect,
            commands::effects::read_effect,
            commands::effects::save_effect,
            commands::effects::check_effect,
            commands::effects::copy_ring,
            commands::effects::import_effect,
            commands::backgrounds::import_background,
            commands::effects::preview_effect,
            commands::effects::press_effect_key,
            commands::effects::stop_effect_preview,
            commands::effects::effect_still,
            commands::resources::list_resources,
            commands::resources::read_resource,
            commands::resources::add_resource_files,
            commands::resources::pick_resource_files,
            commands::resources::make_resource_folder,
            commands::resources::rename_resource,
            commands::resources::move_resource,
            commands::resources::delete_resource,
            commands::resources::restore_resource,
            commands::resources::gif_facts,
            commands::resources::resource_file,
            commands::resources::add_gif,
            commands::resources::set_sprite_timing,
            commands::resources::use_as_sprite,
            commands::scripts::check_widget,
            commands::scripts::format_luau,
            commands::scripts::refresh_half_types,
            commands::packages::widget_options,
            commands::packages::choose_secret,
            commands::packages::waiting_secrets,
            commands::packages::preview_widget,
            commands::packages::preview_resize,
            commands::packages::preview_options,
            commands::packages::stop_preview,
            commands::scripts::lsp_start,
            commands::scripts::lsp_send,
            commands::scripts::lsp_stop,
            commands::backgrounds::request_still,
            commands::backgrounds::built_in_still,
            commands::backgrounds::set_preview_time,
            commands::keyboard::keyboard,
            commands::keyboard::default_backups_folder,
            commands::keyboard::pick_backups_folder,
            commands::keyboard::keyboard_backups,
            commands::keyboard::backup_updates,
            commands::keyboard::back_up_keyboard,
            commands::keyboard::install_glassdeck,
            commands::keyboard::update_glassdeck,
            commands::keyboard::check_update_again,
            commands::keyboard::send_update_again,
            commands::keyboard::restore_flux_software,
            commands::keyboard::restart_key_scanner,
            commands::keyboard::key_travel,
            commands::keyboard::set_key_actuation,
            commands::keyboard::pick_backup,
            commands::keyboard::import_backup,
            commands::keyboard::export_backup,
            commands::keyboard::reveal_backup,
            commands::app::reveal_app_log,
            commands::keyboard::save_keyboard_logs,
        ])
        .events(collect_events![GlassdeckdUpdate, PreviewUpdate, EffectPreviewUpdate, CanvasUpdate, VideoUpdate, WidgetLayerUpdate, lsp::LspMessage, lsp::LspExited, stills::StillUpdate, trial::PackageTried, mcp::LibraryChanged, keyboard::SetupUpdate, keyboard_update::UpdateProgress, QuitState, ApplyQuestion])
        .constant("PANEL_SIZE", library::panel_size())
        .constant("WIDGET_AREA", library::widget_area())
        .constant("SMALLEST_WIDGET", library::SMALLEST_WIDGET)
        .constant("BUILT_IN_BACKGROUND", glassdeck_proto::BUILT_IN_BACKGROUND)
        .constant("BUILT_IN_EFFECT", glassdeck_proto::BUILT_IN_EFFECT)
        .constant("EFFECT_SCALE", glassdeck_gpu::key_effects::EFFECT_SCALE)
        .constant("EFFECT_ROOM_AROUND_KEY", glassdeck_gpu::key_effects::AROUND_KEY)
        .constant("IMAGE_EXTENSIONS", images::EXTENSIONS)
        .constant("VIDEO_EXTENSIONS", commands::backgrounds::VIDEO_EXTENSIONS)
        .error_handling(ErrorHandlingMode::Result)
        // Option values are serde_json::Value, whose numbers JavaScript parses as doubles anyway.
        .dangerously_cast_bigints_to_number()
        .disable_serde_phases()
}

/// Shows `text` in a box only when nothing reads the output, as when the app is opened from the Start menu.
fn stop_starting(text: &str, error: &dyn std::fmt::Display) -> ! {
    eprintln!("{text}\nerror: {error:#}");
    if !glassdeck_platform::log::has_output() {
        // SAFETY: both strings outlive the call, and it needs no window.
        unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(texts::APP), MB_OK | MB_ICONERROR) };
    }
    std::process::exit(1);
}

fn data_folder() -> DataFolder {
    DataFolder::find_to_write().unwrap_or_else(|error| {
        let text = match &error {
            DataFolderError::NoAppData => texts::NO_APPDATA.to_owned(),
            DataFolderError::PrivateCopy { .. } => texts::PRIVATE_COPY.to_owned(),
            DataFolderError::Unusable { folder, .. } => texts::data_folder_unusable(folder),
        };
        stop_starting(&text, &error)
    })
}

/// Lets the pages load the library's pictures and stills.
fn allow_stills(app: &tauri::AppHandle) {
    let Ok(root) = library::root() else { return };
    let scope = app.asset_protocol_scope();
    for folder in [root.clone(), stills::thumbnails(&root)] {
        if let Err(e) = scope.allow_directory(&folder, true) {
            eprintln!("allowing stills in {}: {e}", folder.display());
        }
    }
}

fn main() {
    let bindings = bindings();
    let secrets = Arc::new(ChosenSecrets::new(glassdeck_platform::secrets::system()));
    #[cfg(debug_assertions)]
    bindings.export(Typescript::default(), BINDINGS).expect("exporting TypeScript bindings");

    let data = data_folder();
    let log = data.logs().join(logged::APP_LOG);
    if !glassdeck_platform::log::has_output()
        && let Err(e) = glassdeck_platform::log::to_file(&log)
    {
        stop_starting(&texts::log_unusable(&log), &e);
    }
    match glassdeck_platform::preferences::locale() {
        Ok(locale) => glassdeck_luau::set_locale(locale),
        Err(e) => eprintln!("error: {e:#}; previews use the default locale"),
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| tray::show(app)))
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let app = window.app_handle();
                match app.state::<Settings>().on_close() {
                    OnClose::Tray => tray::hide(app),
                    OnClose::Quit => quit::ask(app),
                }
            }
            tauri::WindowEvent::Resized(_) => match window.is_minimized() {
                Ok(minimized) => tray::follow_minimized(window.app_handle(), minimized),
                Err(e) => eprintln!("reading whether the window is minimized: {e}"),
            },
            _ => {}
        })
        .manage(Settings::open(&data.app()))
        .manage(Quit::default())
        .manage(OpenQuestion::default())
        .manage(tray::Minimized::default())
        .manage(Glassdeckd::new(data.glassdeckd_log()))
        .manage(keyboard::Running::default())
        .manage(keyboard::BackupUpdates::default())
        .manage(keyboard::ListedBackups::default())
        .manage(key_actuations::KeyActuations::open(&data.app()))
        .manage(LibraryCopies::default())
        .manage(Arc::clone(&secrets))
        .invoke_handler(bindings.invoke_handler())
        .setup(move |app| {
            bindings.mount_events(app);
            if let Err(e) = projects::recover(&data) {
                eprintln!("error: putting the library back after an import that stopped halfway: {e:#}");
            }
            tray::install(app.handle())?;
            commands::keyboard::keep_key_actuations(app.handle().clone());
            app.manage(Preview::start(app.handle().clone(), Arc::clone(&secrets)));
            app.manage(EffectPreview::start(app.handle().clone(), native_libraries().ok()));
            app.manage(Conversions::default());
            app.manage(WidgetLayer::start(app.handle().clone(), Arc::clone(&secrets)));
            app.manage(CanvasPreview::start(app.handle().clone(), native_libraries().ok(), Arc::clone(&secrets)));
            app.manage(stills::Stills::start(app.handle().clone(), native_libraries().ok()));
            allow_stills(app.handle());
            if let Err(e) = lsp::clear_temporary(&lsp::temporary_root()) {
                eprintln!("deleting the language servers' old files: {e}");
            }
            app.manage(lsp::PackageTypes::default());
            let lsp_events = app.handle().clone();
            app.manage(lsp::Sessions::new(move |output| {
                let emitted = match output {
                    lsp::Output::Message(message) => message.emit(&lsp_events),
                    lsp::Output::Exited { session, problem } => {
                        if let Some(problem) = problem {
                            logged("running a language server", &anyhow!("{problem}"), ());
                        }
                        lsp::LspExited { session }.emit(&lsp_events)
                    }
                };
                if let Err(e) = emitted {
                    eprintln!("emitting a language server event: {e}");
                }
            }));
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                handle.state::<Glassdeckd>().relay_events(handle.clone()).await;
            });
            mcp::start(app.handle().clone(), &data);
            // Last, as the window's commands need everything above.
            for window in &app.config().app.windows {
                tauri::WebviewWindowBuilder::from_config(app.handle(), window)?.data_directory(data.app().join("browser")).build()?;
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("running the Glassdeck app")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                app.state::<lsp::Sessions>().stop_all();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn committed_bindings_match_the_rust_types() {
        let fresh = std::env::temp_dir().join("glassdeck-desktop-bindings.ts");
        bindings().export(Typescript::default(), &fresh).expect("exporting TypeScript bindings");
        let committed = std::fs::read_to_string(BINDINGS).unwrap_or_default();
        let fresh = std::fs::read_to_string(&fresh).expect("reading the fresh bindings");
        assert!(committed == fresh, "src/bindings.ts is stale: run the app in debug once (pnpm tauri dev) and commit it");
    }

    /// Tauri refuses a command missing from build.rs's manifest or the capability ("not allowed"),
    /// which the mock frontend never shows.
    #[test]
    fn every_command_the_frontend_calls_is_allowed() {
        let bindings = std::fs::read_to_string(BINDINGS).expect("reading the bindings");
        let manifest = include_str!("../build.rs");
        let capability = include_str!("../capabilities/default.json");
        let called: Vec<&str> = bindings.split("__TAURI_INVOKE").filter(|call| call.starts_with('<') || call.starts_with("(\"")).filter_map(|call| call.split('"').nth(1)).collect();
        assert!(!called.is_empty(), "no commands found in the bindings");
        for command in called {
            assert!(manifest.contains(&format!("\"{command}\"")), "{command} is missing from build.rs's command manifest");
            let permission = format!("\"allow-{}\"", command.replace('_', "-"));
            assert!(capability.contains(&permission), "{permission} is missing from capabilities/default.json");
        }
    }
}
