//! The Tauri application: plugins, commands, events and the main window.

use std::process::ExitCode;

use sk_core::win::dialog::{self, Icon};
use sk_core::win::single_instance::{self, SingleInstanceError};
use tauri::{AppHandle, Builder, Context, Manager, RunEvent, Runtime};
use tauri_specta::{collect_commands, collect_events};

use crate::state::AppState;
use crate::webview2::Lang;
use crate::{commands, events, journal, progress, window};

/// Opens the main window and runs until it is closed. Returns, unlike `App::run`: the log
/// must still get its last lines. `windows` is the language of Windows.
///
/// If the window of the program is already open, it comes to the front, and this process ends
/// inside `build`. If only the command line is at work, there is no window to show.
pub fn run(windows: Lang) -> tauri::Result<ExitCode> {
    let state = AppState::load();
    let lang = Lang::chosen(state.config().ui.language, windows);
    let app = configure(only_one(Builder::default(), &state), state).build(context())?;
    match single_instance::acquire() {
        // Until the end of the program.
        Ok(guard) => {
            app.manage(guard);
        }
        Err(SingleInstanceError::AlreadyRunning) => {
            tracing::error!("SaveKeeper is already running without a window");
            if let Err(error) = dialog::message("SaveKeeper", running_text(lang), Icon::Error) {
                tracing::error!(%error, "the dialog about the other program failed");
            }
            return Ok(ExitCode::FAILURE);
        }
        // Nobody else is known to be running, and the user needs the program.
        Err(error) => tracing::error!(%error, "no lock against a second instance"),
    }
    let code = app.run_return(on_run_event);
    Ok(u8::try_from(code).map_or(ExitCode::FAILURE, ExitCode::from))
}

/// The plugins of the real program only: they look for its other instance and keep the place of
/// its window. The first one must be the first of all.
fn only_one<R: Runtime>(builder: Builder<R>, state: &AppState) -> Builder<R> {
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
        window::activate(app);
    }));
    match window::keep_place(state.data_dir.as_ref().ok()) {
        Some(plugin) => builder.plugin(plugin),
        None => builder,
    }
}

fn running_text(lang: Lang) -> &'static str {
    match lang {
        Lang::Ru => {
            "SaveKeeper уже работает: например, идёт бэкап из командной строки. Дождитесь его \
             окончания и запустите программу снова."
        }
        Lang::En => {
            "SaveKeeper is already running, for example a backup from the command line. Wait for \
             it to finish and start the program again."
        }
    }
}

/// The program ends, however it was closed: the last changes of the selection are not in
/// their file yet.
fn on_run_event<R: Runtime>(app: &AppHandle<R>, event: RunEvent) {
    if let RunEvent::Exit = event {
        app.state::<AppState>().selection_files.write_all();
    }
}

/// Every command and event of the UI (SPEC-11 §4.1, §4.2): what is missing here neither works
/// nor gets into `app/src/bindings.ts`. After a change run `cargo xtask bindings`.
///
/// A command also needs `allow-<command>` in `capabilities/main.json`, the closed list of
/// SPEC-11 §4.8.
pub fn api<R: Runtime>() -> tauri_specta::Builder<R> {
    tauri_specta::Builder::new()
        .commands(collect_commands![
            commands::backup::default_backup_name,
            commands::backup::delete_stale_partial,
            commands::backup::estimate_backup,
            commands::backup::estimate_size,
            commands::backup::finalize_backup,
            commands::backup::get_backup_result,
            commands::backup::get_locked,
            commands::backup::get_running_apps,
            commands::backup::retry_locked,
            commands::backup::start_backup::<tauri::Wry>,
            commands::config::get_config,
            commands::config::llm_health_check,
            commands::findings::add_user_finding::<tauri::Wry>,
            commands::findings::ignore_unknown,
            commands::games::get_manifest_info,
            commands::games::update_manifest::<tauri::Wry>,
            commands::jobs::cancel_job,
            commands::jobs::get_scan_progress,
            commands::journal::get_journal,
            commands::llm::answer_cloud_confirmation,
            commands::llm::clear_llm_api_key,
            commands::llm::find_llm_servers,
            commands::llm::get_cloud_confirmation,
            commands::llm::get_recommended_models,
            commands::llm::llm_preview,
            commands::llm::probe_llm_server,
            commands::llm::set_llm_api_key,
            commands::restore::find_backups,
            commands::restore::get_restore_state,
            commands::restore::restore_close,
            commands::restore::restore_conflicts,
            commands::restore::restore_install_programs::<tauri::Wry>,
            commands::restore::restore_open::<tauri::Wry>,
            commands::restore::restore_plan,
            commands::scan::get_report,
            commands::scan::get_start_info,
            commands::scan::list_recent_scans,
            commands::scan::load_scan,
            commands::scan::start_scan::<tauri::Wry>,
            commands::selection::get_selection,
            commands::selection::reset_selection,
            commands::selection::update_selection,
            commands::settings::change_setting::<tauri::Wry>,
            commands::settings::check_extra_roots,
            commands::settings::get_settings,
            commands::system::app_info,
            commands::system::get_environment,
            commands::system::list_drives,
            commands::system::open_path,
            commands::window::clear_taskbar_error::<tauri::Wry>,
            commands::window::close_request_shown,
            commands::window::confirm_close::<tauri::Wry>,
            commands::window::show_window::<tauri::Wry>,
        ])
        .events(collect_events![
            events::BackupFinished,
            events::BackupLocked,
            events::CloseRequested,
            events::CloudConfirmationAsked,
            events::JobFinished,
            progress::ScanProgressDto,
            events::JobEvent,
            events::JournalChanged,
            events::ManifestUpdated,
            events::RestoreOpened,
            events::RestoreProgramsFinished,
            events::UserFinding,
        ])
}

/// Plugins, state, commands and events.
fn configure<R: Runtime>(builder: Builder<R>, state: AppState) -> Builder<R> {
    let api = api();
    builder
        .manage(state)
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(api.invoke_handler())
        .setup(move |app| {
            // Without this `Event::emit` panics.
            api.mount_events(app);
            journal::announce(app.handle());
            // Tauri answers with a panic. It gets into the log too, but this says what failed.
            window::prepare(app)
                .inspect_err(|error| tracing::error!(%error, "the window was not created"))?;
            Ok(())
        })
        .on_window_event(window::on_event)
}

/// `tauri.conf.json`, the capabilities and, in a production build, the frontend.
fn context<R: Runtime>() -> Context<R> {
    tauri::generate_context!()
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
