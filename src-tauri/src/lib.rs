mod app_config;
mod audio;
mod autostart;
mod commands;
mod controller;
mod credentials;
mod diagnostics;
mod geometry;
mod persistence;
mod providers;
mod shell;
mod translators;
mod updates;

use app_config::AppConfig;
use audio::capture::AudioState;
use credentials::{CredentialState, CredentialStore};
use providers::ProviderState;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::Manager;

static EXIT_ALLOWED: AtomicBool = AtomicBool::new(false);

fn install_tls_crypto_provider() {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        rustls::crypto::ring::default_provider()
            .install_default()
            .expect("failed to install the TLS crypto provider");
    }
}

pub(crate) fn exit_now(app: &tauri::AppHandle) {
    EXIT_ALLOWED.store(true, Ordering::SeqCst);
    app.exit(0);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    install_tls_crypto_provider();

    let context = tauri::generate_context!();
    let credential_service = context.config().identifier.clone();
    let credential_state = CredentialState(Mutex::new(CredentialStore::load(credential_service)));

    let (controller, actions) = controller::AppController::new();
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(shell::page_menu::plugin());
    #[cfg(target_os = "macos")]
    let builder = builder.plugin(tauri_nspanel::init());
    #[cfg(not(target_os = "macos"))]
    let builder = builder.plugin(
        tauri_plugin_autostart::Builder::new()
            .app_name(context.config().identifier.clone())
            .build(),
    );

    builder
        .manage(AudioState::new())
        .manage(ProviderState::default())
        .manage(credential_state)
        .manage(controller)
        .setup(move |app| {
            let first_launch = AppConfig::never_saved(app.handle());
            let mut config = AppConfig::load(app.handle());
            shell::install(app, &config.locale)?;
            config.overlay.frame =
                shell::overlay_frame::restore(app.handle(), config.overlay.frame);
            if first_launch {
                // Saved at once, so only this launch is the first.
                let _ = config.save(app.handle());
            }
            app.state::<controller::AppController>()
                .start(app.handle().clone(), config, actions);
            updates::install(app.handle());
            if first_launch {
                // Nothing can be translated before a service has its key, and a new icon
                // in the menu bar does not say so: the page that asks for one is opened.
                let _ = shell::show_settings(app.handle());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::credentials::get_credential_status,
            commands::credentials::set_provider_credential,
            commands::credentials::test_connection,
            commands::session_store::list_sessions,
            commands::session_store::read_session,
            commands::session_store::rename_session,
            commands::session_store::delete_sessions,
            commands::session_export::export_sessions,
            shell::windowing::show_settings_window,
            autostart::get_autostart_status,
            autostart::set_autostart_enabled,
            autostart::open_autostart_settings,
            shell::overlay_pointer::set_overlay_interactive_height,
            shell::overlay_pointer::set_overlay_noting,
            shell::overlay_chrome::set_overlay_panel,
            shell::overlay_chrome::overlay_panel_drawn,
            shell::overlay_chrome::overlay_panel_painted,
            shell::overlay_chrome::set_overlay_chrome_size,
            shell::overlay_drag::drag_overlay,
            controller::controller_action,
            controller::subscribe_controller,
            updates::update_status,
            updates::check_for_updates,
            updates::set_auto_check_updates,
            updates::download_update,
            updates::install_update,
        ])
        .build(context)
        .expect("error while building tauri application")
        .run(|app_handle, event| {
            use tauri::Manager;
            match event {
                #[cfg(target_os = "macos")]
                tauri::RunEvent::Reopen { .. } => {
                    let _ = shell::show_settings(app_handle);
                }
                tauri::RunEvent::ExitRequested { api, .. }
                    if !EXIT_ALLOWED.load(Ordering::SeqCst) =>
                {
                    api.prevent_exit();
                    let _ = app_handle
                        .state::<controller::AppController>()
                        .request(controller::ControllerRequest::Exit);
                }
                _ => {}
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installs_tls_crypto_provider_once() {
        install_tls_crypto_provider();
        install_tls_crypto_provider();
        assert!(rustls::crypto::CryptoProvider::get_default().is_some());
    }
}
