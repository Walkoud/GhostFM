//! Etat partage entre l'interface (thread principal) et les threads de fond
//! (moteur, adaptateurs de jeu). Aucun appel bloquant GSMTC n'est fait ici.

use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

pub use crate::core::engine::{EngineSnapshot, LogLevel, Phase};

pub const APP_NAME: &str = "GhostFM";
pub const REPO_URL: &str = "https://github.com/Walkoud/GhostFM";
pub const MAX_LOGS: usize = 250;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusLevel {
    Neutral,
    Ok,
    Busy,
    Warning,
    Error,
}

#[derive(Clone, Debug)]
pub struct AdapterView {
    pub level: StatusLevel,
    pub headline: String,
    pub detail: String,
}

impl AdapterView {
    pub fn neutral(headline: impl Into<String>, detail: impl Into<String>) -> Self {
        Self { level: StatusLevel::Neutral, headline: headline.into(), detail: detail.into() }
    }
    pub fn ok(headline: impl Into<String>, detail: impl Into<String>) -> Self {
        Self { level: StatusLevel::Ok, headline: headline.into(), detail: detail.into() }
    }
    pub fn busy(headline: impl Into<String>, detail: impl Into<String>) -> Self {
        Self { level: StatusLevel::Busy, headline: headline.into(), detail: detail.into() }
    }
    pub fn warning(headline: impl Into<String>, detail: impl Into<String>) -> Self {
        Self { level: StatusLevel::Warning, headline: headline.into(), detail: detail.into() }
    }
    pub fn error(headline: impl Into<String>, detail: impl Into<String>) -> Self {
        Self { level: StatusLevel::Error, headline: headline.into(), detail: detail.into() }
    }
}

#[derive(Clone, Debug)]
pub struct LogEntry {
    pub time: String,
    pub source: &'static str,
    pub level: LogLevel,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct UiSnapshot {
    pub engine: EngineSnapshot,
    pub valorant: AdapterView,
    pub cs2: AdapterView,
    pub logs: Vec<LogEntry>,
}

pub struct UiState {
    pub engine: EngineSnapshot,
    pub valorant: AdapterView,
    pub cs2: AdapterView,
    pub logs: VecDeque<LogEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Settings {
    pub master_enabled: bool,
    pub valorant_enabled: bool,
    pub cs2_enabled: bool,
    /// Langue de l'interface (anglais par defaut). `serde(default)` garde la
    /// compatibilite avec les anciens settings.json sans ce champ.
    #[serde(default)]
    pub language: crate::i18n::Lang,
    /// Verification automatique des mises a jour au demarrage.
    #[serde(default = "default_true")]
    pub auto_update_check: bool,
}

fn default_true() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            master_enabled: true,
            valorant_enabled: true,
            cs2_enabled: true,
            language: crate::i18n::Lang::En,
            auto_update_check: true,
        }
    }
}

pub fn app_data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir());
    let dir = base.join("GhostFM");
    // Migration douce depuis l'ancien nom (AutoMediaPause) : au premier
    // lancement de GhostFM, on recopie reglages et journal s'ils existent.
    static MIGRATE: std::sync::Once = std::sync::Once::new();
    MIGRATE.call_once(|| {
        let legacy = base.join("AutoMediaPause");
        if !dir.exists() && legacy.is_dir() {
            let _ = fs::create_dir_all(&dir);
            for name in ["settings.json", "app.log", "app.log.bak"] {
                let from = legacy.join(name);
                if from.is_file() {
                    let _ = fs::copy(&from, dir.join(name));
                }
            }
        }
    });
    dir
}

pub fn settings_path() -> PathBuf {
    app_data_dir().join("settings.json")
}

pub fn log_path() -> PathBuf {
    app_data_dir().join("app.log")
}

impl Settings {
    pub fn load() -> Self {
        let path = settings_path();
        match fs::read_to_string(&path) {
            Ok(raw) => serde_json::from_str::<Settings>(&raw).unwrap_or_else(|_| {
                let _ = fs::copy(&path, path.with_extension("json.bak"));
                Settings::default()
            }),
            Err(_) => Settings::default(),
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        let dir = app_data_dir();
        fs::create_dir_all(&dir)?;
        let path = settings_path();
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self).unwrap_or_default())?;
        fs::rename(tmp, path)
    }
}

impl Default for EngineSnapshot {
    fn default() -> Self {
        Self {
            master_enabled: true,
            valorant_enabled: true,
            cs2_enabled: true,
            active_game: None,
            phase: Phase::Idle,
            holding_media: false,
            paused_labels: Vec::new(),
            last_action: String::new(),
        }
    }
}

/// Callback declenche quand l'etat change (utilise par la GUI pour se
/// redessiner sans boucle de rafraichissement permanente : 0 % de GPU au repos).
type Notifier = Arc<dyn Fn() + Send + Sync>;

pub struct SharedState {
    inner: Mutex<UiState>,
    log_file: PathBuf,
    notifier: Mutex<Option<Notifier>>,
    auto_update_check: std::sync::atomic::AtomicBool,
}

impl SharedState {
    pub fn new(initial: &Settings, cs2_port: u16) -> Self {
        let engine = EngineSnapshot {
            master_enabled: initial.master_enabled,
            valorant_enabled: initial.valorant_enabled,
            cs2_enabled: initial.cs2_enabled,
            ..EngineSnapshot::default()
        };
        let state = UiState {
            engine,
            valorant: AdapterView::neutral(
                crate::i18n::tr("val_wait_h"),
                crate::i18n::tr("val_wait_d"),
            ),
            cs2: AdapterView::neutral(
                crate::i18n::tr_args("cs2_ready_h", &[("port", &cs2_port.to_string())]),
                crate::i18n::tr("cs2_ready_d"),
            ),
            logs: VecDeque::with_capacity(MAX_LOGS),
        };
        Self {
            inner: Mutex::new(state),
            log_file: log_path(),
            notifier: Mutex::new(None),
            auto_update_check: std::sync::atomic::AtomicBool::new(initial.auto_update_check),
        }
    }

    pub fn auto_update_check(&self) -> bool {
        self.auto_update_check.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn set_auto_update_check(&self, enabled: bool) {
        self.auto_update_check.store(enabled, std::sync::atomic::Ordering::Relaxed);
    }

    /// Enregistre la fonction de reveil de la GUI (appelee a chaque mise a jour).
    pub fn set_notifier(&self, notifier: Notifier) {
        *self.notifier.lock().unwrap_or_else(|p| p.into_inner()) = Some(notifier);
    }

    /// Reveille la GUI si elle est ouverte. Ne bloque jamais les adaptateurs.
    fn notify(&self) {
        let guard = self.notifier.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(notifier) = guard.as_ref() {
            notifier();
        }
    }

    pub fn snapshot(&self) -> UiSnapshot {
        let guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        UiSnapshot {
            engine: guard.engine.clone(),
            valorant: guard.valorant.clone(),
            cs2: guard.cs2.clone(),
            logs: guard.logs.iter().cloned().collect(),
        }
    }

    pub fn set_engine(&self, mut engine: EngineSnapshot) {
        // La "derniere action" est produite en francais par le moteur : on la
        // traduit ici dans la langue courante de l'interface.
        engine.last_action = crate::i18n::localize_log(&engine.last_action);
        let mut guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        guard.engine = engine;
        drop(guard);
        self.notify();
    }

    pub fn set_valorant(&self, view: AdapterView) {
        let mut guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        guard.valorant = view;
        drop(guard);
        self.notify();
    }

    pub fn set_cs2(&self, view: AdapterView) {
        let mut guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        guard.cs2 = view;
        drop(guard);
        self.notify();
    }

    pub fn log(&self, source: &'static str, level: LogLevel, text: impl Into<String>) {
        // Journal (interface + app.log) dans la langue courante de l'app.
        let text = crate::i18n::localize_log(&text.into());
        let source = crate::i18n::localize_source(source);
        let now = chrono::Local::now();
        let entry = LogEntry {
            time: now.format("%H:%M:%S").to_string(),
            source,
            level,
            text: text.clone(),
        };
        // Le verrou reste tenu pendant l'ecriture fichier : plusieurs threads
        // (moteur, Valorant, CS2) journalisent en meme temps et sans cela
        // leurs lignes pouvaient s'entrelacer dans app.log.
        let mut guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if guard.logs.len() >= MAX_LOGS {
            guard.logs.pop_front();
        }
        guard.logs.push_back(entry);

        // Journal fichier best-effort : une erreur d'ecriture ne doit jamais
        // perturber le controle de la musique.
        if let Some(parent) = self.log_file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&self.log_file) {
            let _ = writeln!(
                file,
                "{} [{:?}] [{}] {}",
                now.format("%Y-%m-%d %H:%M:%S"),
                level,
                source,
                text
            );
        }
        drop(guard);
        self.notify();
    }
}
