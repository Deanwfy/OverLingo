use crate::app_config::AppConfig;
use crate::controller::AppController;
use crate::credentials::CredentialState;
use crate::providers::{self, Verdict};
use std::collections::HashMap;
use tauri::{AppHandle, Manager, State};

#[tauri::command]
pub fn get_credential_status(
    state: State<'_, CredentialState>,
) -> Result<HashMap<String, String>, String> {
    let store = state.0.lock().map_err(|error| error.to_string())?;
    Ok(store.masked())
}

#[tauri::command]
pub fn set_provider_credential(
    provider: String,
    secret: String,
    state: State<'_, CredentialState>,
    controller: State<'_, AppController>,
) -> Result<HashMap<String, String>, String> {
    let masked = {
        let mut store = state.0.lock().map_err(|error| error.to_string())?;
        store.set(&provider, &secret)?;
        store.masked()
    };
    controller.credentials_changed();
    Ok(masked)
}

/// Tries the stored key on the provider's own endpoint. The answer is not kept.
#[tauri::command]
pub async fn test_connection(app: AppHandle, provider: String) -> Verdict {
    let api_key = app
        .state::<CredentialState>()
        .0
        .lock()
        .map(|store| store.get(&provider).to_owned())
        .unwrap_or_default();
    match crate::translators::probe(&provider, &AppConfig::load(&app)) {
        Ok(probe) if !api_key.is_empty() => providers::probe(probe, &api_key).await,
        _ => Verdict::Failed,
    }
}
