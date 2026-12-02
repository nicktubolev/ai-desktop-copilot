mod capture;
mod commands;
mod context;
mod documents;
mod error;
mod model;
mod profiles;
mod provider;
mod recording;
mod settings;
mod shortcuts;
mod speech;
mod storage;
mod store;
mod tray;
mod turns;

#[cfg(test)]
mod tests;

use tauri::Manager;
use tauri_specta::{collect_commands, collect_events, Builder};

fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            commands::list_conversations,
            commands::create_conversation,
            commands::get_conversation,
            commands::submit_turn,
            commands::cancel_turn,
            commands::reconcile_turn,
            commands::refresh_conversation,
            commands::check_external_activity,
            commands::list_provider_sessions,
            commands::list_models,
            commands::import_provider_session,
            commands::add_project,
            commands::list_projects,
            commands::remove_project,
            commands::set_conversation_project,
            storage::delete_conversation,
            profiles::list_profiles,
            profiles::create_profile,
            profiles::update_profile,
            profiles::delete_profile,
            profiles::set_conversation_profile,
            profiles::list_profile_documents,
            profiles::add_profile_document,
            profiles::remove_profile_document,
            storage::discard_attachment,
            capture::capture_screen,
            documents::attach_document,
            recording::start_recording,
            recording::stop_recording,
            recording::cancel_recording,
            recording::recording_status,
            recording::speech_status,
            recording::download_speech_model,
            shortcuts::shortcut_status,
            settings::get_settings,
            settings::update_settings,
        ])
        .events(collect_events![shortcuts::ShortcutTriggered, settings::Settings, recording::RecordingEvent])
        // Timestamps are epoch milliseconds, far below 2^53.
        .dangerously_cast_bigints_to_number()
        .disable_serde_phases()
        .constant("PROVIDER_KINDS", model::ProviderKind::ALL)
        .constant("DOCUMENT_EXTENSIONS", [documents::TEXT_EXTENSIONS, documents::RICH_EXTENSIONS].concat())
        .constant("RECORDING_SOURCES", recording::RecordingSource::ALL)
        .constant("TRANSCRIPTION_LANGUAGES", speech::TranscriptionLanguage::ALL)
        .constant("THEMES", settings::Theme::ALL)
        .constant("RESPONSE_EFFORTS", provider::ResponseEffort::ALL)
        .constant("SPEECH_MODELS", speech::SpeechModel::ALL)
        .constant("MAX_VOCABULARY_CHARS", speech::MAX_VOCABULARY_CHARS)
        .constant("MIN_WINDOW_OPACITY", settings::MIN_WINDOW_OPACITY)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = specta_builder();

    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_window_state::Builder::new().build())
        .manage(shortcuts::ShortcutRegistry::default())
        .manage(recording::Recorder::default())
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            builder.mount_events(app);
            recording::clean_abandoned_audio(app.handle());
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let store = tauri::async_runtime::block_on(store::Store::open(&data_dir.join("copilot.db")))?;
            let saved = tauri::async_runtime::block_on(store.settings())?;
            // The Dock icon is visible at launch, so it changes only for menu-bar-only mode.
            if saved.menu_bar_only {
                settings::apply_dock_visibility(app.handle(), true);
            }
            settings::apply(app.handle(), &saved);
            shortcuts::register(app.handle(), &saved.shortcuts);
            tray::install(app.handle())?;
            if let Err(error) = tauri::async_runtime::block_on(storage::sweep(&store, &storage::attachments_dir(app.handle())?)) {
                eprintln!("attachment cleanup skipped: {error}");
            }
            app.manage(turns::Turns::new(store, provider::Providers::new(data_dir.clone())));
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            // Clicking the Dock icon always recovers a hidden window.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                shortcuts::show_main_window(app);
            }
        });
}
