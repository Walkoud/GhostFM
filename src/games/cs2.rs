//! Adaptateur Counter-Strike 2.
//!
//! CS2 expose son etat de jeu via Game State Integration (GSI) : le jeu envoie
//! des POST JSON sur un serveur HTTP local. L'adaptateur :
//!   1. ecoute sur 127.0.0.1:32123,
//!   2. installe le fichier de config GSI dans le dossier cfg de CS2,
//!   3. transforme les payloads en GameEvent (RoundStarted / PlayerDied / ...).
//!
//! Aucun acces memoire, aucune injection, aucun log lu.

use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::Deserialize;
use tiny_http::{Method, Response, Server};

use crate::core::engine::{GameEvent, GameEventKind, GameId, LogLevel};
use crate::core::worker::EngineCommand;
use crate::state::{AdapterView, SharedState};

pub const CS2_GSI_PORT: u16 = 32123;
pub const CS2_GSI_CONFIG_FILE: &str = "gamestate_integration_ghostfm.cfg";
/// Ancien nom de fichier installe par AutoMediaPause : supprime a
/// l'installation pour eviter deux integrations qui envoient les memes donnees.
pub const CS2_GSI_LEGACY_CONFIG_FILES: [&str; 1] = ["gamestate_integration_automediapause.cfg"];
const CS2_APP_ID: u64 = 730;
const GSI_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_BODY_BYTES: u64 = 512 * 1024;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct GsiPayload {
    #[serde(default)]
    pub provider: Provider,
    #[serde(default)]
    pub round: RoundInfo,
    #[serde(default)]
    pub phase_countdowns: PhaseCountdowns,
    #[serde(default)]
    pub player: PlayerInfo,
    #[serde(default)]
    pub map: MapInfo,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Provider {
    #[serde(default)]
    pub appid: Option<u64>,
    #[serde(default)]
    pub steamid: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct RoundInfo {
    #[serde(default)]
    pub phase: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PhaseCountdowns {
    #[serde(default)]
    pub phase: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct MapInfo {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub phase: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PlayerInfo {
    #[serde(default)]
    pub steamid: Option<String>,
    #[serde(default)]
    pub state: Option<PlayerState>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PlayerState {
    #[serde(default)]
    pub health: Option<i64>,
}

impl GsiPayload {
    fn is_cs2(&self) -> bool {
        match self.provider.appid {
            Some(appid) => appid == CS2_APP_ID,
            None => true,
        }
    }

    fn round_phase(&self) -> Option<&str> {
        non_empty(self.round.phase.as_deref()).or_else(|| non_empty(self.phase_countdowns.phase.as_deref()))
    }

    fn health(&self) -> Option<i64> {
        self.player.state.as_ref().and_then(|state| state.health)
    }

    /// Vrai si le `player` GSI decrit encore le joueur local. En spectateur,
    /// CS2 peut remplacer `player` par le joueur observe (steamid different).
    fn player_is_local(&self) -> bool {
        match (
            non_empty(self.provider.steamid.as_deref()),
            non_empty(self.player.steamid.as_deref()),
        ) {
            (Some(provider_id), Some(player_id)) => provider_id == player_id,
            _ => true,
        }
    }
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|s| !s.is_empty())
}

fn phase_is_live(phase: &str) -> bool {
    matches!(phase.to_ascii_lowercase().as_str(), "live" | "bomb" | "defuse")
}

/// Detecteur pur CS2 : transforme une suite de payloads GSI en evenements.
/// Aucune entree/sortie ici, donc testable directement.
pub struct Cs2Detector {
    in_round: bool,
    alive: bool,
    last_phase: Option<String>,
    last_health: Option<i64>,
}

impl Default for Cs2Detector {
    fn default() -> Self {
        Self::new()
    }
}

impl Cs2Detector {
    pub fn new() -> Self {
        Self { in_round: false, alive: true, last_phase: None, last_health: None }
    }

    pub fn reset(&mut self) {
        self.in_round = false;
        self.alive = true;
        self.last_phase = None;
        self.last_health = None;
    }

    pub fn process(&mut self, payload: &GsiPayload) -> Vec<GameEventKind> {
        if !payload.is_cs2() {
            return Vec::new();
        }
        let phase = payload.round_phase().map(|s| s.to_ascii_lowercase());
        self.last_phase = phase.clone();
        let health = payload.health();
        self.last_health = health;

        let live = phase.as_deref().map(phase_is_live).unwrap_or(false);
        let mut events = Vec::new();

        if live {
            if !self.in_round {
                self.in_round = true;
                self.alive = true;
                events.push(GameEventKind::RoundStarted);
            }
            if self.alive {
                // Mort soit par sante a 0, soit parce que la camera est passee
                // sur un autre joueur (steamid different du joueur local).
                let died = health == Some(0) || !payload.player_is_local();
                if died {
                    self.alive = false;
                    events.push(GameEventKind::PlayerDied);
                }
            }
        } else {
            if self.in_round {
                self.in_round = false;
                events.push(GameEventKind::RoundEnded);
            }
            // Nouveau round imminent : on repart "vivant" pour le prochain live.
            self.alive = true;
        }
        events
    }
}

pub fn phase_label(phase: &str) -> &'static str {
    use crate::i18n::tr;
    match phase.to_ascii_lowercase().as_str() {
        "live" | "bomb" | "defuse" => tr("cs2_phase_live"),
        "freezetime" => tr("cs2_phase_freezetime"),
        "over" => tr("cs2_phase_over"),
        "warmup" => tr("cs2_phase_warmup"),
        "gameover" => tr("cs2_phase_gameover"),
        "intermission" | "halftime" => tr("cs2_phase_halftime"),
        "timeout" | "timeout_t" | "timeout_ct" | "paused" => tr("cs2_phase_timeout"),
        _ => tr("cs2_phase_unknown"),
    }
}

fn describe_payload(payload: &GsiPayload) -> AdapterView {
    use crate::i18n::{tr, tr_args};
    let phase = payload.round_phase().unwrap_or("");
    let phase_text = phase_label(phase);
    let map = non_empty(payload.map.name.as_deref()).unwrap_or_else(|| tr("cs2_map_unknown"));
    let health = payload.health();

    if phase_is_live(phase) {
        if health == Some(0) || !payload.player_is_local() {
            AdapterView::busy(
                tr("cs2_dead_h"),
                tr_args("cs2_dead_d", &[("map", map), ("phase", phase_text)]),
            )
        } else {
            let hp = health
                .map(|h| tr_args("cs2_hp", &[("hp", &h.to_string())]))
                .unwrap_or_default();
            AdapterView::ok(
                tr("cs2_round_h"),
                tr_args("cs2_round_d", &[("map", map), ("hp", &hp)]),
            )
        }
    } else if matches!(phase.to_ascii_lowercase().as_str(), "freezetime" | "warmup" | "over") {
        AdapterView::neutral(
            tr_args("cs2_phase_h", &[("phase", phase_text)]),
            tr_args("cs2_phase_d", &[("map", map)]),
        )
    } else if payload.map.phase.is_some() || payload.player.state.is_some() {
        AdapterView::neutral(tr("cs2_menu_h"), tr_args("cs2_menu_d", &[("map", map)]))
    } else {
        AdapterView::neutral(tr("cs2_connected_h"), tr("cs2_connected_d"))
    }
}

fn cs2_ready_view(port: u16) -> AdapterView {
    AdapterView::neutral(
        crate::i18n::tr_args("cs2_ready_h", &[("port", &port.to_string())]),
        crate::i18n::tr("cs2_ready_d"),
    )
}

fn cs2_disabled_view() -> AdapterView {
    AdapterView::neutral(crate::i18n::tr("cs2_disabled_h"), crate::i18n::tr("cs2_disabled_d"))
}

fn cs2_wait_view() -> AdapterView {
    AdapterView::neutral(
        crate::i18n::tr("cs2_wait_h"),
        crate::i18n::tr_args("cs2_wait_d", &[("sec", &GSI_TIMEOUT.as_secs().to_string())]),
    )
}

/// Boucle du serveur GSI. Separee de `spawn_cs2_adapter` pour les tests et le
/// mode `--self-test`.
pub fn serve_cs2(
    server: Server,
    port: u16,
    tx: Sender<EngineCommand>,
    shared: Arc<SharedState>,
    enabled: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) {
    let mut detector = Cs2Detector::new();
    let mut last_seen: Option<Instant> = None;
    let mut last_error_log: Option<Instant> = None;
    let mut was_enabled = enabled.load(Ordering::Relaxed);
    let mut active_data = false;
    // Dernier payload recu (pour re-traduire la carte CS2 si la langue change).
    let mut last_payload: Option<GsiPayload> = None;
    let mut lang_epoch = crate::i18n::epoch();

    while !stop.load(Ordering::Relaxed) {
        let now_enabled = enabled.load(Ordering::Relaxed);
        if now_enabled != was_enabled {
            was_enabled = now_enabled;
            detector.reset();
            active_data = false;
            last_payload = None;
            if now_enabled {
                shared.set_cs2(cs2_ready_view(port));
            } else {
                shared.set_cs2(cs2_disabled_view());
            }
        }

        // Changement de langue dans l'interface : on republie immediatement
        // les textes de la carte CS2 dans la nouvelle langue.
        let now_epoch = crate::i18n::epoch();
        if now_epoch != lang_epoch {
            lang_epoch = now_epoch;
            let view = if !now_enabled {
                cs2_disabled_view()
            } else if active_data {
                last_payload.as_ref().map(describe_payload).unwrap_or_else(|| cs2_ready_view(port))
            } else if last_seen.is_some() {
                cs2_wait_view()
            } else {
                cs2_ready_view(port)
            };
            shared.set_cs2(view);
        }

        match server.recv_timeout(Duration::from_millis(150)) {
            Ok(Some(mut request)) => {
                if request.method() != &Method::Post {
                    let _ = request.respond(Response::from_string("GhostFM - GSI").with_status_code(200));
                    continue;
                }
                let mut body = String::new();
                let read = request.as_reader().take(MAX_BODY_BYTES).read_to_string(&mut body);
                if read.is_err() {
                    let _ = request.respond(Response::from_string("bad body").with_status_code(400));
                    continue;
                }
                match serde_json::from_str::<GsiPayload>(&body) {
                    Ok(payload) => {
                        let _ = request.respond(Response::from_string("ok").with_status_code(200));
                        if !payload.is_cs2() {
                            continue;
                        }
                        last_seen = Some(Instant::now());
                        active_data = true;

                        if enabled.load(Ordering::Relaxed) {
                            for kind in detector.process(&payload) {
                                let _ = tx.send(EngineCommand::GameEvent(GameEvent::new(GameId::Cs2, kind)));
                            }
                            shared.set_cs2(describe_payload(&payload));
                            last_payload = Some(payload);
                        } else {
                            detector.reset();
                            last_payload = None;
                        }
                    }
                    Err(error) => {
                        let _ = request.respond(Response::from_string("bad json").with_status_code(400));
                        let log_now = last_error_log.is_none_or(|t| t.elapsed() > Duration::from_secs(30));
                        if log_now {
                            last_error_log = Some(Instant::now());
                            shared.log("CS2", LogLevel::Warning, format!("Payload GSI illisible : {error}"));
                        }
                    }
                }
            }
            Ok(None) => {}
            Err(error) => {
                shared.log("CS2", LogLevel::Error, format!("Serveur GSI : {error}"));
                thread::sleep(Duration::from_millis(500));
                continue;
            }
        }

        if let Some(seen) = last_seen {
            if active_data && seen.elapsed() > GSI_TIMEOUT {
                active_data = false;
                detector.reset();
                last_payload = None;
                if enabled.load(Ordering::Relaxed) {
                    let _ = tx.send(EngineCommand::GameEvent(GameEvent::new(GameId::Cs2, GameEventKind::GameInactive)));
                }
                shared.set_cs2(cs2_wait_view());
            }
        }
    }
}

pub fn spawn_cs2_adapter(
    port: u16,
    tx: Sender<EngineCommand>,
    shared: Arc<SharedState>,
    enabled: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        // Apres un redemarrage (notamment une mise a jour automatique), le
        // port peut rester occupe quelques instants par l'ancien processus :
        // on reessaie pendant 10 s avant d'afficher une erreur definitive.
        let bind_deadline = Instant::now() + Duration::from_secs(10);
        let server = loop {
            match Server::http(("127.0.0.1", port)) {
                Ok(server) => break server,
                Err(error) => {
                    if Instant::now() >= bind_deadline || stop.load(Ordering::Relaxed) {
                        let message = format!("Impossible d'ecouter sur 127.0.0.1:{port} : {error}");
                        shared.set_cs2(AdapterView::error(
                            crate::i18n::tr("cs2_error_h"),
                            crate::i18n::tr_args(
                                "cs2_error_d",
                                &[("port", &port.to_string()), ("error", &error.to_string())],
                            ),
                        ));
                        shared.log("CS2", LogLevel::Error, message);
                        return;
                    }
                    thread::sleep(Duration::from_millis(250));
                }
            }
        };

        if enabled.load(Ordering::Relaxed) {
            shared.set_cs2(cs2_ready_view(port));
        } else {
            shared.set_cs2(cs2_disabled_view());
        }
        shared.log("CS2", LogLevel::Info, format!("Serveur GSI en ecoute sur http://127.0.0.1:{port}/"));

        serve_cs2(server, port, tx, shared, enabled, stop);
    })
}

// ---------------------------------------------------------------------------
// Configuration GSI et detection du dossier CS2
// ---------------------------------------------------------------------------

pub fn gsi_config_text(port: u16) -> String {
    format!(
        "\"GhostFM CS2 Integration\"\n{{\n    \"uri\"          \"http://127.0.0.1:{port}/\"\n    \"timeout\"      \"5.0\"\n    \"buffer\"       \"0.1\"\n    \"throttle\"     \"0.1\"\n    \"heartbeat\"    \"10.0\"\n    \"data\"\n    {{\n        \"provider\"             \"1\"\n        \"map\"                  \"1\"\n        \"round\"                \"1\"\n        \"player_id\"            \"1\"\n        \"player_state\"         \"1\"\n        \"player_match_stats\"   \"1\"\n        \"phase_countdowns\"     \"1\"\n    }}\n}}\n"
    )
}

fn steam_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();

    // 1) Chemin officiel dans le registre Windows.
    if let Ok(key) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey("Software\\Valve\\Steam")
    {
        if let Ok(path) = key.get_value::<String, _>("SteamPath") {
            if !path.trim().is_empty() {
                roots.push(PathBuf::from(path.replace('/', "\\")));
            }
        }
    }

    // 2) Emplacements standards.
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Ok(base) = std::env::var(var) {
            roots.push(PathBuf::from(base).join("Steam"));
        }
    }
    roots.push(PathBuf::from(r"C:\Steam"));
    roots.push(PathBuf::from(r"C:\Program Files (x86)\Steam"));

    let mut seen = HashSet::new();
    roots.retain(|p| seen.insert(p.to_string_lossy().to_ascii_lowercase()));
    roots
}

/// Extrait les chemins de bibliotheques Steam depuis `libraryfolders.vdf`.
pub fn parse_library_folders_vdf(text: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split('"').map(str::trim).filter(|s| !s.is_empty()).collect();
        // Format moderne : "path" "D:\\SteamLibrary"
        if parts.len() == 2 && parts[0].eq_ignore_ascii_case("path") {
            out.push(PathBuf::from(parts[1].replace("\\\\", "\\")));
            continue;
        }
        // Ancien format : "1" "D:\\SteamLibrary"
        if parts.len() == 2 && parts[0].parse::<u32>().is_ok() {
            let value = parts[1];
            if value.contains(":\\") || value.contains(":/") || value.starts_with("\\\\") {
                out.push(PathBuf::from(value.replace("\\\\", "\\")));
            }
        }
    }
    out
}

/// Dossiers cfg candidats pour un dossier racine Steam donne.
pub fn cs2_cfg_dirs_in_steam_root(root: &Path) -> Vec<PathBuf> {
    let mut libraries = vec![root.to_path_buf()];
    let vdf = root.join("steamapps").join("libraryfolders.vdf");
    if let Ok(text) = fs::read_to_string(&vdf) {
        libraries.extend(parse_library_folders_vdf(&text));
    }

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for library in libraries {
        let candidates = [
            library.join("steamapps").join("common").join("Counter-Strike Global Offensive").join("game").join("csgo").join("cfg"),
            library.join("steamapps").join("common").join("Counter-Strike Global Offensive").join("csgo").join("cfg"),
        ];
        for candidate in candidates {
            if candidate.is_dir() && seen.insert(candidate.to_string_lossy().to_ascii_lowercase()) {
                out.push(candidate);
            }
        }
    }
    out
}

/// Cherche le dossier cfg de CS2 dans toutes les bibliotheques Steam connues.
pub fn find_cs2_cfg_dirs() -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for root in steam_roots() {
        for dir in cs2_cfg_dirs_in_steam_root(&root) {
            if seen.insert(dir.to_string_lossy().to_ascii_lowercase()) {
                out.push(dir);
            }
        }
    }
    out
}

pub fn gsi_config_path(cfg_dir: &Path) -> PathBuf {
    cfg_dir.join(CS2_GSI_CONFIG_FILE)
}

/// Installe (ou met a jour) la config GSI dans un dossier cfg donne.
pub fn install_gsi_config_in(cfg_dir: &Path, port: u16) -> std::io::Result<PathBuf> {
    fs::create_dir_all(cfg_dir)?;
    let path = gsi_config_path(cfg_dir);
    fs::write(&path, gsi_config_text(port))?;
    for legacy in CS2_GSI_LEGACY_CONFIG_FILES {
        let _ = fs::remove_file(cfg_dir.join(legacy));
    }
    Ok(path)
}

/// Cherche CS2 puis installe la config. Retourne le chemin ecrit.
pub fn install_cs2_config(port: u16) -> Result<PathBuf, String> {
    let dirs = find_cs2_cfg_dirs();
    let Some(cfg_dir) = dirs.first() else {
        return Err(
            "CS2 introuvable. Verifie que Counter-Strike 2 est installe dans Steam, ou copie la config a la main dans ...\\Counter-Strike Global Offensive\\game\\csgo\\cfg\\."
                .to_string(),
        );
    };
    install_gsi_config_in(cfg_dir, port).map_err(|e| format!("Ecriture impossible dans {} : {e}", cfg_dir.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn payload(value: serde_json::Value) -> GsiPayload {
        serde_json::from_value(value).expect("payload should parse")
    }

    fn live(health: i64, player_id: &str) -> GsiPayload {
        payload(json!({
            "provider": {"name": "Counter-Strike: Global Offensive", "appid": 730, "steamid": "local"},
            "map": {"name": "de_mirage", "phase": "live"},
            "round": {"phase": "live"},
            "player": {"steamid": player_id, "state": {"health": health}}
        }))
    }

    fn phase(phase: &str) -> GsiPayload {
        payload(json!({
            "provider": {"name": "Counter-Strike: Global Offensive", "appid": 730, "steamid": "local"},
            "map": {"name": "de_mirage", "phase": phase},
            "round": {"phase": phase},
            "player": {"steamid": "local", "state": {"health": 100}}
        }))
    }

    #[test]
    fn full_round_cycle_emits_expected_events() {
        let mut det = Cs2Detector::new();
        assert!(det.process(&phase("freezetime")).is_empty());
        assert_eq!(det.process(&live(100, "local")), vec![GameEventKind::RoundStarted]);
        assert!(det.process(&live(100, "local")).is_empty());
        assert_eq!(det.process(&live(0, "local")), vec![GameEventKind::PlayerDied]);
        assert!(det.process(&live(0, "local")).is_empty());
        assert_eq!(det.process(&phase("over")), vec![GameEventKind::RoundEnded]);
        assert!(det.process(&phase("over")).is_empty());
        assert!(det.process(&phase("freezetime")).is_empty());
        assert_eq!(det.process(&live(100, "local")), vec![GameEventKind::RoundStarted]);
    }

    #[test]
    fn spectating_another_player_counts_as_death() {
        let mut det = Cs2Detector::new();
        assert_eq!(det.process(&live(100, "local")), vec![GameEventKind::RoundStarted]);
        assert_eq!(det.process(&live(100, "teammate")), vec![GameEventKind::PlayerDied]);
        assert!(det.process(&live(42, "teammate")).is_empty());
        assert!(det.process(&live(100, "local")).is_empty());
        assert_eq!(det.process(&phase("over")), vec![GameEventKind::RoundEnded]);
    }

    #[test]
    fn death_before_death_round_end_does_not_duplicate_or_resurrect() {
        let mut det = Cs2Detector::new();
        det.process(&live(100, "local"));
        det.process(&live(0, "local"));
        assert_eq!(det.process(&phase("over")), vec![GameEventKind::RoundEnded]);
        det.process(&phase("freezetime"));
        assert_eq!(det.process(&live(100, "local")), vec![GameEventKind::RoundStarted]);
    }

    #[test]
    fn fallback_to_phase_countdowns_when_round_missing() {
        let mut det = Cs2Detector::new();
        let p = payload(json!({
            "provider": {"appid": 730},
            "phase_countdowns": {"phase": "live"},
            "player": {"state": {"health": 100}}
        }));
        assert_eq!(det.process(&p), vec![GameEventKind::RoundStarted]);
        let p_dead = payload(json!({
            "provider": {"appid": 730},
            "phase_countdowns": {"phase": "live"},
            "player": {"state": {"health": 0}}
        }));
        assert_eq!(det.process(&p_dead), vec![GameEventKind::PlayerDied]);
    }

    #[test]
    fn other_games_are_ignored() {
        let mut det = Cs2Detector::new();
        let p = payload(json!({
            "provider": {"name": "Dota 2", "appid": 570},
            "round": {"phase": "live"},
            "player": {"state": {"health": 100}}
        }));
        assert!(det.process(&p).is_empty());
    }

    #[test]
    fn reset_forgets_previous_state() {
        let mut det = Cs2Detector::new();
        det.process(&live(100, "local"));
        det.reset();
        assert_eq!(det.process(&live(100, "local")), vec![GameEventKind::RoundStarted]);
    }

    #[test]
    fn missing_health_does_not_kill() {
        let mut det = Cs2Detector::new();
        let p = payload(json!({
            "provider": {"appid": 730, "steamid": "local"},
            "round": {"phase": "live"},
            "player": {"steamid": "local"}
        }));
        assert_eq!(det.process(&p), vec![GameEventKind::RoundStarted]);
        assert!(det.process(&p).is_empty());
    }

    #[test]
    fn vdf_parser_handles_modern_and_legacy_formats() {
        let vdf = r#"
"libraryfolders"
{
    "0"
    {
        "path"      "C:\\Program Files (x86)\\Steam"
        "label"     ""
        "apps"
        {
            "730"   "12345"
        }
    }
    "1"
    {
        "path"      "D:\\SteamLibrary"
    }
    "2"  "E:\\Jeux\\Steam"
}
"#;
        let libs = parse_library_folders_vdf(vdf);
        assert!(libs.contains(&PathBuf::from(r"C:\Program Files (x86)\Steam")));
        assert!(libs.contains(&PathBuf::from(r"D:\SteamLibrary")));
        assert!(libs.contains(&PathBuf::from(r"E:\Jeux\Steam")));
        assert!(!libs.iter().any(|p| p.to_string_lossy().contains("12345")));
    }

    #[test]
    fn cfg_detection_and_install_work_on_a_fake_steam_library() {
        let base = std::env::temp_dir().join(format!(
            "amp_cs2_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let main = base.join("Steam");
        let lib = base.join("SteamLibrary");
        let cfg = lib.join("steamapps/common/Counter-Strike Global Offensive/game/csgo/cfg");
        fs::create_dir_all(&cfg).unwrap();
        fs::create_dir_all(main.join("steamapps")).unwrap();
        fs::write(
            main.join("steamapps/libraryfolders.vdf"),
            format!("\"libraryfolders\"\n{{\n  \"0\"\n  {{\n    \"path\" \"{}\"\n  }}\n}}\n", lib.display().to_string().replace('\\', "\\\\")),
        )
        .unwrap();

        let dirs = cs2_cfg_dirs_in_steam_root(&main);
        assert!(dirs.iter().any(|d| d == &cfg));

        // Un ancien fichier AutoMediaPause est nettoye a l'installation.
        fs::write(cfg.join(CS2_GSI_LEGACY_CONFIG_FILES[0]), "legacy").unwrap();
        let written = install_gsi_config_in(&cfg, 32123).unwrap();
        assert_eq!(written.file_name().unwrap().to_string_lossy(), CS2_GSI_CONFIG_FILE);
        assert!(!cfg.join(CS2_GSI_LEGACY_CONFIG_FILES[0]).exists());
        let text = fs::read_to_string(&written).unwrap();
        assert!(text.contains("\"GhostFM CS2 Integration\""));
        assert!(text.contains("\"uri\"          \"http://127.0.0.1:32123/\""));
        assert!(text.contains("\"round\"                \"1\""));
        assert!(text.contains("\"player_state\"         \"1\""));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn config_text_points_to_requested_port() {
        let text = gsi_config_text(45678);
        assert!(text.contains("http://127.0.0.1:45678/"));
        assert!(gsi_config_text(1).contains("\"heartbeat\""));
    }

    #[test]
    fn cs2_card_texts_follow_the_selected_language() {
        use crate::i18n::{epoch, set_lang, Lang};
        let live = payload(json!({
            "provider": {"appid": 730, "steamid": "1"},
            "round": {"phase": "live"},
            "map": {"name": "de_mirage", "phase": "live"},
            "player": {"steamid": "1", "state": {"health": 100}}
        }));

        set_lang(Lang::En);
        let before = epoch();
        let en_ready = cs2_ready_view(32123);
        let en_live = describe_payload(&live);
        assert!(en_ready.headline.contains("GSI server ready"), "{}", en_ready.headline);
        assert!(en_live.detail.contains("de_mirage"), "{}", en_live.detail);
        assert!(en_live.detail.contains("music paused"), "{}", en_live.detail);

        set_lang(Lang::Fr);
        assert!(epoch() > before, "l'epoch doit changer avec la langue");
        let fr_ready = cs2_ready_view(32123);
        let fr_live = describe_payload(&live);
        assert!(fr_ready.headline.contains("Serveur GSI"), "{}", fr_ready.headline);
        assert!(fr_live.detail.contains("musique en pause"), "{}", fr_live.detail);

        set_lang(Lang::De);
        let de_ready = cs2_ready_view(32123);
        let de_live = describe_payload(&live);
        assert!(de_ready.headline.contains("GSI-Server bereit"), "{}", de_ready.headline);
        assert!(de_live.detail.contains("Musik pausiert"), "{}", de_live.detail);
        assert!(de_live.detail != fr_live.detail, "la carte CS2 doit changer avec la langue");

        set_lang(Lang::En);
    }
}
