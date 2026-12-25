//! The engines that install their own assets: what a machine must hold of them, and the
//! requests that change it.

use super::{engine, engine_of, route_config_error, Codes, Process, CATALOG, ENGINES};
use crate::app_config::RouteConfig;
use crate::providers::process::{self, Asset, Status};
use crate::providers::Failure;
use std::collections::HashMap;
use std::path::PathBuf;

/// Whether a language's pack is all on the device: its recognition and its translation.
fn whole(status: &Status, code: &str) -> bool {
    [&status.recognition, &status.translation]
        .iter()
        .all(|held| held.get(code) == Some(&Asset::Installed))
}

/// Whether the engine can start anything: it runs here, and two languages are whole with
/// a translation between them.
pub(super) fn usable(status: &Status) -> bool {
    let paired = |(from, to): &(String, String)| whole(status, from) && whole(status, to);
    status.available && status.pairs.iter().any(paired)
}

/// The languages a route still needs installed before it can start: to the user a language
/// is one pack, so both whole, whichever halves this direction uses. Nothing for an engine
/// that installs nothing, and nothing for a route that is held back by something else,
/// which is said first.
pub(crate) fn route_needs(
    route: &RouteConfig,
    assets: &HashMap<String, Option<Status>>,
) -> Vec<String> {
    let Some(id) = engine_of(&route.model) else {
        return Vec::new();
    };
    let status = assets.get(id).and_then(Option::as_ref);
    let Some(status) = status.filter(|status| status.available) else {
        return Vec::new();
    };
    if route_config_error(route).is_some() {
        return Vec::new();
    }
    let (source, target) = (&route.source_language, &route.target_language);
    let mut needs = Vec::new();
    for code in [source, target] {
        if !whole(status, code) {
            needs.push(code.clone());
        }
    }
    let paired = |(from, to): &(String, String)| from == source && to == target;
    if needs.is_empty() && !status.pairs.iter().any(paired) {
        // Both there and still nothing between them: the target is the one to look at.
        needs.push(target.clone());
    }
    needs
}

/// The engines that install assets and can run on this machine. The rest are not shown.
pub(crate) fn asset_engines() -> impl Iterator<Item = &'static str> {
    let runs = |process: &Process| (process.binary)().is_some();
    ENGINES
        .iter()
        .filter(move |entry| entry.process.as_ref().is_some_and(runs))
        .map(|entry| entry.id)
}

pub(super) fn process_binary(id: &str) -> Result<PathBuf, Failure> {
    let process = engine(id).and_then(|entry| entry.process.as_ref());
    let process = process.ok_or_else(|| format!("{id} installs nothing"))?;
    (process.binary)().ok_or_else(|| Failure::coded("engineUnavailable", "the engine is not here"))
}

/// Every language the engine's models name, which is what its status is asked about.
fn engine_languages(id: &str) -> Vec<String> {
    let mut codes = CATALOG
        .models
        .iter()
        .filter(|entry| entry.engine == id)
        .flat_map(|entry| [&entry.languages.source, &entry.languages.target])
        .flatten()
        .flat_map(|codes| match codes {
            Codes::Inline(codes) => codes.clone(),
            Codes::Set(_) => Vec::new(),
        })
        .collect::<Vec<_>>();
    codes.sort();
    codes.dedup();
    codes
}

/// Asks an engine what this machine has.
pub(crate) async fn asset_status(id: &str) -> Result<Status, Failure> {
    process::status(&process_binary(id)?, &engine_languages(id)).await
}

/// Installs what the engine needs to recognise `language`, reporting progress as a
/// fraction. `keep` names the languages in use, which it must not give up to make room.
pub(crate) async fn install_asset(
    id: &str,
    language: &str,
    keep: &[String],
    progress: impl FnMut(f64),
) -> Result<(), Failure> {
    process::install(&process_binary(id)?, language, keep, progress).await
}

/// Gives up the engine's hold on what recognises `language`; the system removes it later.
pub(crate) async fn release_asset(id: &str, language: &str) -> Result<(), Failure> {
    process::release(&process_binary(id)?, language).await
}

/// Has the engine ask the system to download what translates `language`, in a window with
/// this title and prompt, and returns once the system is done with the window.
pub(crate) async fn download_translation(
    id: &str,
    language: &str,
    window: (&str, &str),
) -> Result<(), Failure> {
    process::download(&process_binary(id)?, language, window).await
}

/// Whether the system would offer to download what translates the first language into the
/// second: it does not for one that is installed or on its way. Nothing is shown.
pub(crate) async fn translation_offered(
    id: &str,
    pair: (&str, Option<&str>),
) -> Result<bool, Failure> {
    process::offered(&process_binary(id)?, pair).await
}
