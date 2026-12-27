//! Thread du moteur : possede le controleur GSMTC et traite, dans l'ordre,
//! les evenements de jeu et les commandes de l'interface.

use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use crate::core::engine::{
    AutomationEngine, GameEvent, GameId, LogLevel, LogLine,
};
use crate::media::WindowsMediaController;
use crate::state::{EngineSnapshot, Settings, SharedState};

pub enum EngineCommand {
    GameEvent(GameEvent),
    SetMasterEnabled(bool),
    SetGameEnabled(GameId, bool),
    SimulateRoundStart,
    SimulateDeath,
    ForceResume,
    SetLanguage(crate::i18n::Lang),
    SetAutoUpdate(bool),
    Shutdown,
}

fn emit(shared: &SharedState, logs: Vec<LogLine>) {
    for line in logs {
        shared.log(line.source, line.level, line.text);
    }
}

fn save_settings(shared: &SharedState, snapshot: &EngineSnapshot) {
    let settings = Settings {
        master_enabled: snapshot.master_enabled,
        valorant_enabled: snapshot.valorant_enabled,
        cs2_enabled: snapshot.cs2_enabled,
        language: crate::i18n::current(),
        auto_update_check: shared.auto_update_check(),
    };
    if let Err(error) = settings.save() {
        shared.log("Config", LogLevel::Warning, format!("Parametres non sauvegardes : {error}"));
    }
}

pub fn spawn_engine_worker(
    rx: Receiver<EngineCommand>,
    shared: Arc<SharedState>,
    settings: Settings,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let media = Box::new(WindowsMediaController::new());
        let mut engine = AutomationEngine::new(
            settings.master_enabled,
            settings.valorant_enabled,
            settings.cs2_enabled,
            media,
        );
        shared.set_engine(engine.snapshot());
        shared.log(
            "Moteur",
            LogLevel::Info,
            format!(
                "Demarre. Valorant: {}, CS2: {}, automatisation: {}",
                if settings.valorant_enabled { "actif" } else { "inactif" },
                if settings.cs2_enabled { "actif" } else { "inactif" },
                if settings.master_enabled { "activee" } else { "desactivee" }
            ),
        );

        loop {
            let command = match rx.recv() {
                Ok(command) => command,
                Err(_) => break,
            };
            match command {
                EngineCommand::Shutdown => break,
                EngineCommand::GameEvent(event) => {
                    let logs = engine.handle_event(event);
                    emit(&shared, logs);
                    shared.set_engine(engine.snapshot());
                }
                EngineCommand::SetMasterEnabled(enabled) => {
                    let logs = engine.set_master_enabled(enabled);
                    emit(&shared, logs);
                    let snapshot = engine.snapshot();
                    save_settings(&shared, &snapshot);
                    shared.set_engine(snapshot);
                }
                EngineCommand::SetGameEnabled(game, enabled) => {
                    let logs = engine.set_game_enabled(game, enabled);
                    emit(&shared, logs);
                    let snapshot = engine.snapshot();
                    save_settings(&shared, &snapshot);
                    shared.set_engine(snapshot);
                }
                EngineCommand::SimulateRoundStart => {
                    let logs = engine.simulate_round_start();
                    emit(&shared, logs);
                    shared.set_engine(engine.snapshot());
                }
                EngineCommand::SimulateDeath => {
                    let logs = engine.simulate_death();
                    emit(&shared, logs);
                    shared.set_engine(engine.snapshot());
                }
                EngineCommand::ForceResume => {
                    let logs = engine.force_resume();
                    emit(&shared, logs);
                    shared.set_engine(engine.snapshot());
                }
                EngineCommand::SetLanguage(lang) => {
                    crate::i18n::set_lang(lang);
                    let snapshot = engine.snapshot();
                    save_settings(&shared, &snapshot);
                    // Republie la "derniere action" dans la nouvelle langue.
                    shared.set_engine(snapshot);
                }
                EngineCommand::SetAutoUpdate(enabled) => {
                    shared.set_auto_update_check(enabled);
                    let snapshot = engine.snapshot();
                    save_settings(&shared, &snapshot);
                }
            }
        }

        // Fermeture : ne jamais laisser la musique bloquee en pause.
        emit(&shared, engine.shutdown());
        shared.set_engine(engine.snapshot());
        shared.log("Moteur", LogLevel::Info, "Arret.");
    })
}
