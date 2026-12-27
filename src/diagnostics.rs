//! Diagnostics en ligne de commande, sans interface graphique.
//! Utilises par `ghostfm-cli.exe` (et par les options de debug du GUI).

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::capture::DxgiCapture;
use crate::config::AppConfig;
use crate::core::worker::{spawn_engine_worker, EngineCommand};
use crate::detectors::HudDetector;
use crate::frame::{Frame, FrameSource};
use crate::games::cs2::{spawn_cs2_adapter, CS2_GSI_PORT};
use crate::state::{Settings, SharedState, APP_NAME};

fn http_post_json(port: u16, body: &str) -> Result<String, String> {
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
        .map_err(|e| format!("connexion impossible : {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    write!(
        stream,
        "POST / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    )
    .map_err(|e| format!("ecriture impossible : {e}"))?;
    let mut response = String::new();
    let _ = stream.read_to_string(&mut response);
    let first_line = response.lines().next().unwrap_or("<vide>").to_string();
    if !first_line.contains("200") {
        return Err(format!("reponse HTTP inattendue : {first_line}"));
    }
    Ok(first_line)
}

/// Auto-test sans effet de bord durable : liste les sessions multimedia,
/// initialise le detecteur HUD, capture un frame DXGI, puis fait tourner la
/// chaine complete CS2 (POST GSI -> detecteur -> moteur -> GSMTC).
pub fn run_self_test() -> bool {
    println!("{APP_NAME} - auto-test");
    let mut ok = true;

    // 1) Etat des medias Windows visibles (lecture seule).
    match crate::media::windows::debug_live_sessions() {
        sessions if sessions.is_empty() => {
            println!("[info] Aucune session multimedia Windows active pour le moment.")
        }
        sessions => {
            println!("[info] Sessions multimedia Windows visibles :");
            for session in sessions {
                println!("       - {session}");
            }
        }
    }

    // 2) Detecteur HUD Valorant (templates + machine a etats), sans capture.
    let cfg = AppConfig::default();
    match HudDetector::new(cfg.hud_boxes.clone()) {
        Ok(_) => println!("[OK]   Detecteur HUD Valorant initialise (templates charges)."),
        Err(error) => {
            println!("[FAIL] Detecteur HUD Valorant : {error}");
            ok = false;
        }
    }

    // 3) Capture DXGI d'un frame (peut echouer si aucune session bureau, ex. service).
    match DxgiCapture::new() {
        Ok(mut cap) => {
            let mut frame = Frame { width: 0, height: 0, bgra: Vec::new(), timestamp_sec: 0.0 };
            match cap.next_frame_into(&mut frame) {
                Ok(true) => println!("[OK]   Capture DXGI operationnelle ({}x{}).", frame.width, frame.height),
                Ok(false) => println!("[info] Capture DXGI initialisee, aucune nouvelle image disponible pour l'instant."),
                Err(error) => println!("[info] Capture DXGI initialisee mais lecture d'image impossible : {error}"),
            }
        }
        Err(error) => println!("[info] Capture DXGI indisponible dans cet environnement : {error}"),
    }

    // 4) Chaine complete CS2 : serveur GSI -> detecteur -> moteur -> journal.
    let settings = Settings::default();
    let shared = Arc::new(SharedState::new(&settings, CS2_GSI_PORT));
    let (tx, rx) = mpsc::channel::<EngineCommand>();
    let stop = Arc::new(AtomicBool::new(false));
    let enabled = Arc::new(AtomicBool::new(true));
    let worker = spawn_engine_worker(rx, Arc::clone(&shared), settings.clone());
    let cs2 = spawn_cs2_adapter(
        CS2_GSI_PORT,
        tx.clone(),
        Arc::clone(&shared),
        Arc::clone(&enabled),
        Arc::clone(&stop),
    );

    // Attendre que le serveur GSI soit pret.
    // Le CLI tourne en anglais par defaut (meme table i18n que le GUI).
    crate::i18n::set_lang(crate::i18n::Lang::En);
    let ready_deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let headline = shared.snapshot().cs2.headline;
        if headline.contains("ready") || headline.contains("unavailable") {
            break;
        }
        if Instant::now() > ready_deadline {
            break;
        }
        thread::sleep(Duration::from_millis(40));
    }
    let initial_cs2 = shared.snapshot().cs2;
    if !initial_cs2.headline.contains("ready") {
        println!("[FAIL] Serveur GSI CS2 : {} - {}", initial_cs2.headline, initial_cs2.detail);
        ok = false;
    } else {
        println!("[OK]   Serveur GSI CS2 en ecoute sur 127.0.0.1:{CS2_GSI_PORT}.");
        let payloads = [
            r#"{"provider":{"name":"Counter-Strike: Global Offensive","appid":730,"steamid":"local"},"map":{"name":"de_mirage","phase":"freezetime"},"round":{"phase":"freezetime"},"player":{"steamid":"local","state":{"health":100}}}"#,
            r#"{"provider":{"name":"Counter-Strike: Global Offensive","appid":730,"steamid":"local"},"map":{"name":"de_mirage","phase":"live"},"round":{"phase":"live"},"player":{"steamid":"local","state":{"health":100}}}"#,
            r#"{"provider":{"name":"Counter-Strike: Global Offensive","appid":730,"steamid":"local"},"map":{"name":"de_mirage","phase":"live"},"round":{"phase":"live"},"player":{"steamid":"local","state":{"health":0}}}"#,
            r#"{"provider":{"name":"Counter-Strike: Global Offensive","appid":730,"steamid":"local"},"map":{"name":"de_mirage","phase":"over"},"round":{"phase":"over"},"player":{"steamid":"local","state":{"health":0}}}"#,
        ];
        let mut post_ok = true;
        for body in payloads {
            if let Err(error) = http_post_json(CS2_GSI_PORT, body) {
                println!("[FAIL] POST GSI : {error}");
                post_ok = false;
                ok = false;
                break;
            }
            thread::sleep(Duration::from_millis(80));
        }
        thread::sleep(Duration::from_millis(250));
        let snapshot = shared.snapshot();
        let logs: Vec<String> = snapshot.logs.iter().map(|l| l.text.clone()).collect();
        let saw_round = logs.iter().any(|l| l.contains("CS2 : round lance"));
        let saw_death = logs.iter().any(|l| l.contains("CS2 : mort"));
        if post_ok && saw_round && saw_death {
            println!("[OK]   CS2 round lance -> pause demandee, mort -> reprise demandee.");
            for line in logs.iter().filter(|l| l.starts_with("CS2 :")).take(2) {
                println!("       {line}");
            }
            println!(
                "       Etat final : phase={:?}, musique retenue={} -> {}",
                snapshot.engine.phase,
                snapshot.engine.holding_media,
                snapshot.engine.last_action
            );
        } else {
            println!("[FAIL] CS2 : evenements attendus absents (round={saw_round}, mort={saw_death}).");
            for line in logs.iter().rev().take(8).rev() {
                println!("       log: {line}");
            }
            ok = false;
        }
    }

    let _ = tx.send(EngineCommand::Shutdown);
    stop.store(true, Ordering::Relaxed);
    let _ = cs2.join();
    let _ = worker.join();

    // 5) Dossier CS2 detecte sur cette machine (info).
    let dirs = crate::games::cs2::find_cs2_cfg_dirs();
    if dirs.is_empty() {
        println!("[info] Dossier cfg CS2 non detecte sur cette machine (normal si CS2 n'est pas installe).");
    } else {
        for dir in dirs {
            println!("[info] Dossier cfg CS2 detecte : {}", dir.display());
        }
    }

    println!("{}", if ok { "AUTO-TEST REUSSI" } else { "AUTO-TEST EN ECHEC" });
    ok
}

/// Surveillance HUD seule (lecture seule, aucun controle de la musique) :
/// affiche chaque changement d'etat detecte et enregistre l'image
/// correspondante dans `%APPDATA%\GhostFM\hud-watch\`. Sert a
/// diagnostiquer les faux etats (fin de round au debut du round, "vivant"
/// pendant le spectateur, etc.).
pub fn run_hud_watch(seconds: u64) -> bool {
    use crate::state_machine::{GameState, MusicAction, StateMachine};

    println!("{APP_NAME} - surveillance HUD Valorant (lecture seule, aucune action sur la musique)");
    let cfg = AppConfig::default();
    let detector = match HudDetector::new(cfg.hud_boxes.clone()) {
        Ok(detector) => detector,
        Err(error) => {
            println!("[FAIL] Detecteur HUD : {error}");
            return false;
        }
    };
    let mut capture = match DxgiCapture::new() {
        Ok(capture) => capture,
        Err(error) => {
            println!("[FAIL] Capture DXGI : {error}");
            return false;
        }
    };
    let out_dir = std::env::var_os("APPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("GhostFM")
        .join("hud-watch");
    let _ = std::fs::create_dir_all(&out_dir);
    println!("       Images enregistrees dans {}", out_dir.display());
    println!("       Duree : {seconds} s (Ctrl+C pour arreter avant).");

    let mut frame = Frame { width: 0, height: 0, bgra: Vec::new(), timestamp_sec: 0.0 };
    let mut sm = StateMachine::new(cfg.debounce_frames, cfg.cooldown_sec, cfg.pre_pause_buy_phase_sec)
        .with_behavior(0.0, false);
    let start = Instant::now();
    let mut last_raw: Option<String> = None;
    let mut last_action = MusicAction::None;
    let mut last_dump: Option<(String, Instant)> = None;
    let mut dumps = 0usize;
    let mut frames = 0usize;
    let mut unknown_streak = 0u32;

    while start.elapsed() < Duration::from_secs(seconds) {
        let now = start.elapsed().as_secs_f64();
        match capture.next_frame_into(&mut frame) {
            Ok(true) => {
                frames += 1;
                let det = detector.analyze(&frame);
                let action = sm.update(det, now);
                let state = sm.current_state();
                let key = format!("{:?}/{:?}", det.state, det.timer_sec);
                let raw_changed = last_raw.as_deref() != Some(key.as_str());
                if matches!(det.state, GameState::Unknown) {
                    unknown_streak += 1;
                } else {
                    unknown_streak = 0;
                }
                if raw_changed || action != MusicAction::None {
                    let sig = detector.debug_signals(&frame);
                    let flags = format!(
                        "spectator={} killed_by={} hp={} buy={} round_end={} spike={}",
                        sig.spectator_banner,
                        sig.killed_by_panel,
                        sig.hp_digits,
                        detector.is_buy_phase(&frame),
                        detector.is_round_end(&frame),
                        detector.is_spike_planted(&frame),
                    );
                    let stamp = chrono::Local::now().format("%H:%M:%S%.3f");
                    println!(
                        "{stamp}  brut={:?} timer={:?}  action={:?}  confirme={:?}  {flags}",
                        det.state, det.timer_sec, action, state
                    );
                    // Enregistre l'image sur changement d'etat, changement
                    // d'action, ou au plus une fois toutes les 2 s pour un etat
                    // sensible (fin de round, spike, vivant).
                    let sensitive = matches!(
                        det.state,
                        GameState::RoundEnd
                            | GameState::SpikePlantedAlive
                            | GameState::SpikePlantedDead
                            | GameState::LiveAlive
                            | GameState::LiveDead
                    );
                    let due = last_dump
                        .as_ref()
                        .map(|(k, t)| k != &key || t.elapsed() > Duration::from_secs(2))
                        .unwrap_or(true);
                    if raw_changed || action != MusicAction::None || (sensitive && due) {
                        let millis = (now * 1000.0) as u64;
                        let name = format!(
                            "{:06}ms_{:?}_{:?}_{}.png",
                            millis % 1_000_000,
                            det.state,
                            action,
                            dumps
                        );
                        let path = out_dir.join(name);
                        match frame.save_png(&path) {
                            Ok(()) => {
                                dumps += 1;
                                last_dump = Some((key.clone(), Instant::now()));
                                println!("           -> image {}", path.display());
                            }
                            Err(error) => println!("           -> echec sauvegarde image : {error}"),
                        }
                    }
                    last_raw = Some(key);
                    last_action = action;
                }
                let _ = last_action;
                let _ = unknown_streak;
            }
            Ok(false) => {}
            Err(error) => {
                println!("[warn] capture : {error}");
                thread::sleep(Duration::from_millis(500));
            }
        }
        thread::sleep(Duration::from_millis(200));
    }
    println!("[info] {frames} images analysees, {dumps} images enregistrees.");
    true
}

/// Test GSMTC reel : relance brievement une session Windows (de preference
/// celle qui est en pause), la met en pause, la relance, puis restaure son etat.
pub fn run_gsmtc_test() -> bool {
    println!("{APP_NAME} - test GSMTC reel (pause / reprise d'une session Windows)");
    match crate::media::windows::gsmtc_roundtrip_selftest() {
        Ok(lines) => {
            for line in lines {
                println!("       {line}");
            }
            println!("TEST GSMTC REUSSI");
            true
        }
        Err(error) => {
            println!("TEST GSMTC EN ECHEC : {error}");
            false
        }
    }
}
