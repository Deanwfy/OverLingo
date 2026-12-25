//! What the engines that install their own assets have on this machine: asked of them,
//! and changed by installing or removing a language or asking the system for a translation.

use super::model::AssetSnapshot;
use super::{Action, ControllerActor, ControllerRequest};
use crate::providers::process::{Asset, Status};
use crate::translators::{
    asset_engines, asset_status, download_translation, install_asset, release_asset,
    translation_offered,
};
use std::collections::{BTreeSet, HashMap};
use std::time::{Duration, Instant};
use tauri::async_runtime::JoinHandle;
use tokio::sync::mpsc::UnboundedSender;

/// A translation language goes on downloading after the sheet it was asked from closes.
const ARRIVAL_LIMIT: Duration = Duration::from_secs(1800);
const WATCH_POLL: Duration = Duration::from_secs(5);

/// The system tells nobody that it is downloading a translation language, except by not
/// offering to download it again. Asks that of `language` every few seconds and reports
/// it, until the language is installed or no longer on its way.
async fn follow(engine: &'static str, sender: &UnboundedSender<Action>, language: String) {
    let deadline = Instant::now() + ARRIVAL_LIMIT;
    let mut arriving = true;
    while arriving && Instant::now() < deadline {
        let status = asset_status(engine).await;
        let installed =
            |status: &Status, code: &str| status.translation.get(code) == Some(&Asset::Installed);
        arriving = match &status {
            Ok(status) if installed(status, &language) => false,
            Ok(status) => {
                // Beside an installed language, this one is all the system could offer.
                let mut beside = status.translation.keys();
                let beside = beside.find(|code| **code != language && installed(status, code));
                let pair = (language.as_str(), beside.map(String::as_str));
                // A question that failed changes nothing, here as below.
                translation_offered(engine, pair).await != Ok(true)
            }
            Err(_) => true,
        };
        let _ = sender.send(Action::Assets {
            engine,
            status,
            asked: false,
        });
        let _ = sender.send(Action::TranslationArriving {
            engine,
            language: language.clone(),
            arriving,
        });
        if arriving {
            tokio::time::sleep(WATCH_POLL).await;
        }
    }
    if arriving {
        let _ = sender.send(Action::TranslationArriving {
            engine,
            language,
            arriving: false,
        });
    }
}

struct Install {
    fraction: f64,
    task: JoinHandle<()>,
}

/// What is under way for one engine.
#[derive(Default)]
pub(super) struct AssetWork {
    /// Language → its recognition asset on the way.
    installing: HashMap<String, Install>,
    /// Languages whose translation is being followed → whether the system is downloading it.
    following: HashMap<String, bool>,
    /// Languages being given up, while the engine lets go of them.
    removing: BTreeSet<String>,
    /// The system's download sheet is open.
    downloading: bool,
    /// A question about what the machine has is out.
    asking: bool,
    /// Something was done since that question went out, so its answer may be old.
    stale: bool,
}

fn known(engine: &str) -> Option<&'static str> {
    asset_engines().find(|known| *known == engine)
}

impl ControllerActor {
    /// Asks every such engine again. The answers arrive as actions.
    pub(super) fn refresh_assets(&mut self) {
        for engine in asset_engines() {
            self.ask_assets(engine);
        }
    }

    /// One question at a time: each is a process of its own.
    fn ask_assets(&mut self, engine: &'static str) {
        let work = self.asset_work.entry(engine).or_default();
        if std::mem::replace(&mut work.asking, true) {
            work.stale = true;
            return;
        }
        let sender = self.sender.clone();
        tauri::async_runtime::spawn(async move {
            let status = asset_status(engine).await;
            let _ = sender.send(Action::Assets {
                engine,
                status,
                asked: true,
            });
        });
    }

    /// `asked` for the answer to `ask_assets`, which a held start waits for.
    pub(super) fn assets_loaded(
        &mut self,
        engine: &'static str,
        status: Result<Status, String>,
        asked: bool,
    ) {
        // A question that failed changes nothing: what was known still stands.
        if let Ok(status) = status {
            let status = Some(status);
            if self.assets.get(engine) != Some(&status) {
                self.assets.insert(engine.into(), status);
                self.readiness_changed();
            }
        }
        if !asked {
            return;
        }
        let work = self.asset_work.entry(engine).or_default();
        work.asking = false;
        if std::mem::take(&mut work.stale) {
            self.ask_assets(engine);
        } else if !self.asset_work.values().any(|work| work.asking)
            && std::mem::take(&mut self.start_waiting)
        {
            self.start(false);
        }
    }

    pub(super) fn install_asset(&mut self, engine: &str, language: String) {
        let Some(engine) = known(engine) else {
            return;
        };
        // A pack is both of a route's languages, whichever way it translates.
        let routes = [&self.config.routes.system, &self.config.routes.microphone];
        let keep = routes
            .iter()
            .flat_map(|route| [&route.source_language, &route.target_language])
            .cloned()
            .collect::<Vec<_>>();
        let sender = self.sender.clone();
        let work = self.asset_work.entry(engine).or_default();
        if work.installing.contains_key(&language) || work.removing.contains(&language) {
            return;
        }
        let asked = language.clone();
        let task = tauri::async_runtime::spawn(async move {
            let progress = |fraction: f64| {
                let _ = sender.send(Action::AssetProgress {
                    engine,
                    language: language.clone(),
                    fraction,
                });
            };
            let result = install_asset(engine, &language, &keep, progress).await;
            let _ = sender.send(Action::AssetInstalled {
                engine,
                language,
                result,
            });
        });
        let install = Install {
            fraction: 0.0,
            task,
        };
        work.installing.insert(asked, install);
        self.publish();
    }

    /// Stops an install and gives the language up. The system goes on downloading what
    /// an app has asked for and still holds, so ending the request alone stops nothing.
    pub(super) fn cancel_asset(&mut self, engine: &str, language: String) {
        let work = known(engine).and_then(|engine| self.asset_work.get_mut(engine));
        let Some(install) = work.and_then(|work| work.installing.remove(&language)) else {
            return;
        };
        install.task.abort();
        self.remove_asset(engine, language);
    }

    pub(super) fn asset_progress(&mut self, engine: &'static str, language: &str, fraction: f64) {
        let work = self.asset_work.get_mut(engine);
        let install = work.and_then(|work| work.installing.get_mut(language));
        if let Some(install) = install.filter(|install| install.fraction != fraction) {
            install.fraction = fraction;
            self.publish();
        }
    }

    pub(super) fn asset_installed(
        &mut self,
        engine: &'static str,
        language: &str,
        result: Result<(), String>,
    ) {
        if let Some(work) = self.asset_work.get_mut(engine) {
            work.installing.remove(language);
        }
        if let Err(error) = result {
            self.set_notice(error);
        }
        self.refresh_assets();
        self.publish();
    }

    /// Gives up the app's hold on a language's recognition asset. That is all an app does
    /// to remove one: the system deletes the file in its own time, seconds or minutes,
    /// and never while something else holds it. That is not waited for.
    pub(super) fn remove_asset(&mut self, engine: &str, language: String) {
        let Some(engine) = known(engine) else {
            return;
        };
        let work = self.asset_work.entry(engine).or_default();
        if work.installing.contains_key(&language) || !work.removing.insert(language.clone()) {
            return;
        }
        self.publish();
        let sender = self.sender.clone();
        tauri::async_runtime::spawn(async move {
            let result = release_asset(engine, &language).await;
            let status = asset_status(engine).await;
            let _ = sender.send(Action::Assets {
                engine,
                status,
                asked: false,
            });
            let _ = sender.send(Action::AssetRemoved {
                engine,
                language,
                result,
            });
        });
    }

    pub(super) fn asset_removed(
        &mut self,
        engine: &'static str,
        language: &str,
        result: Result<(), String>,
    ) {
        if let Some(work) = self.asset_work.get_mut(engine) {
            work.removing.remove(language);
        }
        if let Err(error) = result {
            self.set_notice(error);
        }
        self.publish();
    }

    /// Asks the system to download a language, in a window that says `prompt`: its sheet
    /// opens there unless the language is installed or on its way. The system picks what
    /// to pair it with.
    pub(super) fn download_translation(&mut self, engine: &str, language: String, prompt: String) {
        let Some(engine) = known(engine) else {
            return;
        };
        let work = self.asset_work.entry(engine).or_default();
        if std::mem::replace(&mut work.downloading, true) {
            return;
        }
        self.publish();
        // The window is the engine's, and to the user it is this app's.
        let title = self.app.package_info().name.clone();
        let sender = self.sender.clone();
        tauri::async_runtime::spawn(async move {
            let result = download_translation(engine, &language, (&title, &prompt)).await;
            let _ = sender.send(Action::TranslationSheetClosed {
                engine,
                language,
                result,
            });
        });
    }

    pub(super) fn translation_sheet_closed(
        &mut self,
        engine: &'static str,
        language: String,
        result: Result<(), String>,
    ) {
        let work = self.asset_work.entry(engine).or_default();
        work.downloading = false;
        match result {
            Ok(()) => {
                if !work.following.contains_key(&language) {
                    work.following.insert(language.clone(), false);
                    let sender = self.sender.clone();
                    tauri::async_runtime::spawn(async move {
                        follow(engine, &sender, language).await;
                    });
                }
            }
            Err(error) => self.set_notice(error),
        }
        self.publish();
    }

    pub(super) fn translation_arriving(
        &mut self,
        engine: &'static str,
        language: String,
        arriving: bool,
    ) {
        let following = &mut self.asset_work.entry(engine).or_default().following;
        let changed = if arriving {
            following.insert(language, true) != Some(true)
        } else {
            following.remove(&language) == Some(true)
        };
        if changed {
            self.publish();
        }
    }

    pub(super) fn handle_asset_request(&mut self, request: ControllerRequest) {
        match request {
            ControllerRequest::RefreshAssets => self.refresh_assets(),
            ControllerRequest::InstallAsset { engine, language } => {
                self.install_asset(&engine, language)
            }
            ControllerRequest::RemoveAsset { engine, language } => {
                self.remove_asset(&engine, language)
            }
            ControllerRequest::CancelAsset { engine, language } => {
                self.cancel_asset(&engine, language)
            }
            ControllerRequest::DownloadTranslation {
                engine,
                language,
                prompt,
            } => self.download_translation(&engine, language, prompt),
            _ => {}
        }
    }

    pub(super) fn asset_snapshots(&self) -> HashMap<String, AssetSnapshot> {
        let idle = AssetWork::default();
        self.assets
            .iter()
            .map(|(engine, status)| {
                let work = self.asset_work.get(engine.as_str()).unwrap_or(&idle);
                let fraction =
                    |(language, install): (&String, &Install)| (language.clone(), install.fraction);
                let arriving = work.following.iter().filter(|(_, arriving)| **arriving);
                let snapshot = AssetSnapshot {
                    status: status.clone(),
                    installing: work.installing.iter().map(fraction).collect(),
                    removing: work.removing.iter().cloned().collect(),
                    arriving: arriving.map(|(language, _)| language.clone()).collect(),
                    downloading: work.downloading,
                };
                (engine.clone(), snapshot)
            })
            .collect()
    }
}
