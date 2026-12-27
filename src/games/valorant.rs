//! Adaptateur Valorant.
//!
//! Valorant n'expose pas l'etat "round en cours / mort" via une API locale
//! stable. L'adaptateur reutilise donc la chaine de detection HUD (capture
//! DXGI en lecture seule + analyse d'images, aucune lecture de logs, aucune
//! injection) publiee sous licence MIT par `secondjb/valorant-hushed`
//! (voir THIRD_PARTY_NOTICES.md). Le code vendorise vit dans `src/valorant_hud`.
//!
//! La presence Riot (lue via le lockfile local du Riot Client) sert de garde :
//! la capture ne tourne que si une partie Valorant autorisee est en cours.
//! La machine a etats HUD produit Pause / Reprendre ; on les traduit en
//! GameEvent generiques pour le moteur central.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::capture::DxgiCapture;
use crate::config::AppConfig;
use crate::core::engine::{GameEvent, GameEventKind, GameId, LogLevel};
use crate::core::worker::EngineCommand;
use crate::detectors::HudDetector;
use crate::frame::{Frame, FrameSource};
use crate::lockfile::{GateStatus, LockfileGate, RiotLockfileGate};
use crate::state::{AdapterView, SharedState};
use crate::state_machine::{GameState, MusicAction, StateMachine};

/// Traduit l'action calculee par la machine a etats HUD en evenement metier.
pub fn event_kind_for_action(action: MusicAction, confirmed_state: GameState) -> Option<GameEventKind> {
    match action {
        MusicAction::None => None,
        MusicAction::Pause => Some(GameEventKind::RoundStarted),
        MusicAction::Resume => match confirmed_state {
            GameState::LiveDead | GameState::SpikePlantedDead => Some(GameEventKind::PlayerDied),
            _ => Some(GameEventKind::RoundEnded),
        },
    }
}

fn new_state_machine(cfg: &AppConfig) -> StateMachine {
    StateMachine::new(cfg.debounce_frames, cfg.cooldown_sec, cfg.pre_pause_buy_phase_sec)
        // Comportement demande : reprise immediate a la mort, pas d'attente
        // pendant le spectateur.
        .with_behavior(0.0, false)
}

fn queue_label(queue_id: &str) -> &str {
    match queue_id.to_ascii_lowercase().as_str() {
        "competitive" => "Competitive",
        "unrated" => "Unrated",
        "swiftplay" => "Swiftplay",
        "premier" => "Premier",
        "spikerush" => "Spike Rush",
        "custom" => "Custom",
        "deathmatch" => "Deathmatch",
        "hurm" => "Team Deathmatch",
        _ => crate::i18n::tr("queue_other"),
    }
}

fn view_for(
    cfg: &AppConfig,
    gate: &GateStatus,
    state: GameState,
    enabled: bool,
    paused_desired: bool,
) -> AdapterView {
    use crate::i18n::{tr as t, tr_args};
    if !enabled {
        return AdapterView::neutral(t("val_disabled_h"), t("val_disabled_d"));
    }
    match gate {
        GateStatus::Inactive => AdapterView::neutral(t("val_wait_h"), t("val_wait_d")),
        GateStatus::UnfocusedHold { queue_id } => AdapterView::neutral(
            tr_args("val_unfocused_h", &[("queue", queue_label(queue_id))]),
            t("val_unfocused_d"),
        ),
        GateStatus::Active { queue_id } => {
            let queue = queue_label(queue_id);
            let with_queue = |key: &str| tr_args(key, &[("queue", queue)]);
            match state {
                GameState::BuyPhase if paused_desired => AdapterView::ok(
                    with_queue("val_round_h"),
                    t("val_round_d"),
                ),
                GameState::BuyPhase => AdapterView::neutral(
                    with_queue("val_buy_h"),
                    tr_args("val_buy_d", &[("sec", &cfg.pre_pause_buy_phase_sec.to_string())]),
                ),
                GameState::LiveAlive | GameState::SpikePlantedAlive => AdapterView::ok(
                    with_queue("val_round_h"),
                    t("val_round_d"),
                ),
                GameState::LiveDead | GameState::SpikePlantedDead => AdapterView::busy(
                    with_queue("val_dead_h"),
                    t("val_dead_d"),
                ),
                GameState::RoundEnd => AdapterView::neutral(
                    with_queue("val_end_h"),
                    t("val_end_d"),
                ),
                GameState::MenuOverlay | GameState::Unknown => AdapterView::neutral(
                    with_queue("val_ingame_h"),
                    t("val_ingame_d"),
                ),
                GameState::Inactive => AdapterView::neutral(
                    with_queue("val_ingame_h"),
                    t("val_search_d"),
                ),
            }
        }
    }
}

fn publish_view(shared: &SharedState, last_key: &mut String, view: AdapterView) {
    let key = format!("{:?}|{}|{}", view.level, view.headline, view.detail);
    if key != *last_key {
        *last_key = key;
        shared.set_valorant(view);
    }
}

fn sleep_interruptible(stop: &AtomicBool, duration: Duration) {
    let deadline = Instant::now() + duration;
    while Instant::now() < deadline && !stop.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(40).min(deadline.saturating_duration_since(Instant::now())));
    }
}

fn send_event(tx: &Sender<EngineCommand>, action: MusicAction, state: GameState) {
    if let Some(kind) = event_kind_for_action(action, state) {
        let _ = tx.send(EngineCommand::GameEvent(GameEvent::new(GameId::Valorant, kind)));
    }
}

fn gate_kind(gate: &GateStatus) -> &'static str {
    match gate {
        GateStatus::Active { .. } => "Active",
        GateStatus::UnfocusedHold { .. } => "UnfocusedHold",
        GateStatus::Inactive => "Inactive",
    }
}

/// Trace compacte des transitions du HUD et de la garde Riot (journal fichier
/// uniquement) : indispensable pour diagnostiquer les faux etats en jeu reel.
fn log_transition(
    shared: &SharedState,
    kind: &str,
    gate: &GateStatus,
    raw: Option<(GameState, Option<u32>)>,
    action: MusicAction,
    confirmed: GameState,
    paused_desired: bool,
) {
    let queue = match gate {
        GateStatus::Active { queue_id } | GateStatus::UnfocusedHold { queue_id } => queue_id.as_str(),
        GateStatus::Inactive => "-",
    };
    let raw_text = raw
        .map(|(state, timer)| format!("{state:?}/{:?}", timer))
        .unwrap_or_else(|| "-".to_string());
    shared.log(
        "Valorant",
        LogLevel::Info,
        format!(
            "HUD: raw={raw_text} action={action:?} confirme={confirmed:?} pause_voulue={paused_desired} gate={kind}({queue})"
        ),
    );
}

pub fn spawn_valorant_adapter(
    tx: Sender<EngineCommand>,
    shared: Arc<SharedState>,
    enabled: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) -> JoinHandle<()> {
    thread::spawn(move || run_valorant_adapter(tx, shared, enabled, stop))
}

fn run_valorant_adapter(
    tx: Sender<EngineCommand>,
    shared: Arc<SharedState>,
    enabled: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) {
    let cfg = AppConfig::default();
    let detector = match HudDetector::new(cfg.hud_boxes.clone()) {
        Ok(detector) => detector,
        Err(error) => {
            shared.set_valorant(AdapterView::error(
                crate::i18n::tr("val_error_h"),
                crate::i18n::tr_args("val_error_d", &[("error", &error.to_string())]),
            ));
            shared.log("Valorant", LogLevel::Error, format!("Initialisation du detecteur HUD impossible : {error}"));
            return;
        }
    };

    let mut gate = RiotLockfileGate::default();
    let mut sm = new_state_machine(&cfg);
    let mut capture: Option<Box<dyn FrameSource>> = None;
    let mut frame_buf: Option<Frame> = None;
    let mut was_enabled = false;
    let mut last_gate = GateStatus::Inactive;
    let mut last_view_key = String::new();
    let mut last_capture_error: Option<Instant> = None;
    let mut last_capture_error_text = String::new();
    let start = Instant::now();

    shared.log("Valorant", LogLevel::Info, "Adaptateur HUD initialise.");

    while !stop.load(Ordering::Relaxed) {
        let now_enabled = enabled.load(Ordering::Relaxed);
        if now_enabled != was_enabled {
            was_enabled = now_enabled;
            capture = None;
            frame_buf = None;
            gate = RiotLockfileGate::default();
            sm = new_state_machine(&cfg);
            last_gate = GateStatus::Inactive;
            last_capture_error = None;
            last_capture_error_text.clear();
            if now_enabled {
                shared.log("Valorant", LogLevel::Info, "Surveillance activee.");
            } else {
                shared.log("Valorant", LogLevel::Info, "Surveillance desactivee.");
            }
        }

        if !now_enabled {
            publish_view(
                &shared,
                &mut last_view_key,
                view_for(&cfg, &GateStatus::Inactive, GameState::Inactive, false, false),
            );
            sleep_interruptible(&stop, Duration::from_millis(200));
            continue;
        }

        let now = start.elapsed().as_secs_f64();
        let gate_status = gate.poll(&cfg);
        let mut sleep_for = Duration::from_millis(250);

        match &gate_status {
            GateStatus::Inactive => {
                capture = None;
                frame_buf = None;
                let action = sm.on_gate_inactive(now);
                let state = sm.current_state();
                let paused_desired = sm.is_music_paused_desired();
                if !matches!(last_gate, GateStatus::Inactive) {
                    log_transition(&shared, "gate", &gate_status, None, action, state, paused_desired);
                } else if action != MusicAction::None {
                    log_transition(&shared, "gate", &gate_status, None, action, state, paused_desired);
                }
                send_event(&tx, action, state);
                if !matches!(last_gate, GateStatus::Inactive) {
                    let _ = tx.send(EngineCommand::GameEvent(GameEvent::new(
                        GameId::Valorant,
                        GameEventKind::GameInactive,
                    )));
                }
                publish_view(&shared, &mut last_view_key, view_for(&cfg, &gate_status, state, true, false));
                sleep_for = Duration::from_millis(900);
            }
            GateStatus::UnfocusedHold { .. } => {
                capture = None;
                frame_buf = None;
                sm.on_unfocused_hold();
                let action = sm.poll_unfocused_hold(now);
                let state = sm.current_state();
                let paused_desired = sm.is_music_paused_desired();
                let changed = gate_kind(&gate_status) != gate_kind(&last_gate);
                if changed || action != MusicAction::None {
                    log_transition(&shared, if changed { "gate" } else { "hud" }, &gate_status, None, action, state, paused_desired);
                }
                send_event(&tx, action, state);
                publish_view(&shared, &mut last_view_key, view_for(&cfg, &gate_status, state, true, paused_desired));
                sleep_for = Duration::from_millis(300);
            }
            GateStatus::Active { .. } => {
                if gate_kind(&gate_status) != gate_kind(&last_gate) {
                    log_transition(
                        &shared,
                        "gate",
                        &gate_status,
                        None,
                        MusicAction::None,
                        sm.current_state(),
                        sm.is_music_paused_desired(),
                    );
                }
                if capture.is_none() {
                    match DxgiCapture::new() {
                        Ok(source) => {
                            capture = Some(Box::new(source));
                            last_capture_error = None;
                            last_capture_error_text.clear();
                        }
                        Err(error) => {
                            let text = format!("{error:#}");
                            publish_view(
                                &shared,
                                &mut last_view_key,
                                AdapterView::warning(
                                    "Valorant : capture HUD indisponible",
                                    format!("{text} - nouvel essai automatique."),
                                ),
                            );
                            let should_log = last_capture_error
                                .map(|t| t.elapsed() > Duration::from_secs(30) || text != last_capture_error_text)
                                .unwrap_or(true);
                            if should_log {
                                last_capture_error = Some(Instant::now());
                                last_capture_error_text = text.clone();
                                shared.log("Valorant", LogLevel::Warning, format!("Capture HUD impossible : {text}"));
                            }
                            sleep_interruptible(&stop, Duration::from_millis(1000));
                            continue;
                        }
                    }
                }

                let buf = frame_buf.get_or_insert_with(|| Frame {
                    width: 0,
                    height: 0,
                    bgra: Vec::new(),
                    timestamp_sec: now,
                });

                let frame_result = match capture.as_mut() {
                    Some(source) => source.next_frame_into(buf),
                    None => Ok(false),
                };

                match frame_result {
                    Ok(has_frame) => {
                        if has_frame {
                            let detection = detector.analyze(buf);
                            let action = sm.update(detection, now);
                            let state = sm.current_state();
                            let paused_desired = sm.is_music_paused_desired();
                            if action != MusicAction::None {
                                log_transition(
                                    &shared,
                                    "hud",
                                    &gate_status,
                                    Some((detection.state, detection.timer_sec)),
                                    action,
                                    state,
                                    paused_desired,
                                );
                            }
                            send_event(&tx, action, state);
                            publish_view(&shared, &mut last_view_key, view_for(&cfg, &gate_status, state, true, paused_desired));
                        }
                    }
                    Err(error) => {
                        capture = None;
                        let text = format!("{error:#}");
                        let should_log = last_capture_error
                            .map(|t| t.elapsed() > Duration::from_secs(30) || text != last_capture_error_text)
                            .unwrap_or(true);
                        if should_log {
                            last_capture_error = Some(Instant::now());
                            last_capture_error_text = text.clone();
                            shared.log("Valorant", LogLevel::Warning, format!("Capture HUD interrompue : {text}"));
                        }
                        sleep_for = Duration::from_millis(600);
                    }
                }
            }
        }

        last_gate = gate_status;
        sleep_interruptible(&stop, sleep_for);
    }

    drop(capture);
    drop(frame_buf);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_action_maps_to_round_started() {
        assert_eq!(
            event_kind_for_action(MusicAction::Pause, GameState::BuyPhase),
            Some(GameEventKind::RoundStarted)
        );
        assert_eq!(
            event_kind_for_action(MusicAction::Pause, GameState::LiveAlive),
            Some(GameEventKind::RoundStarted)
        );
    }

    #[test]
    fn resume_action_maps_to_death_only_when_dead() {
        assert_eq!(
            event_kind_for_action(MusicAction::Resume, GameState::LiveDead),
            Some(GameEventKind::PlayerDied)
        );
        assert_eq!(
            event_kind_for_action(MusicAction::Resume, GameState::SpikePlantedDead),
            Some(GameEventKind::PlayerDied)
        );
        assert_eq!(
            event_kind_for_action(MusicAction::Resume, GameState::RoundEnd),
            Some(GameEventKind::RoundEnded)
        );
        assert_eq!(
            event_kind_for_action(MusicAction::Resume, GameState::Inactive),
            Some(GameEventKind::RoundEnded)
        );
    }

    #[test]
    fn none_action_maps_to_nothing() {
        assert_eq!(event_kind_for_action(MusicAction::None, GameState::LiveAlive), None);
    }

    #[test]
    fn buy_phase_view_reflects_whether_pause_has_triggered() {
        let cfg = AppConfig::default();
        let gate = GateStatus::Active { queue_id: "competitive".to_string() };
        // Langue par defaut : anglais.
        crate::i18n::set_lang(crate::i18n::Lang::En);
        let playing = view_for(&cfg, &gate, GameState::BuyPhase, true, false);
        assert!(playing.headline.contains("buy phase"), "{}", playing.headline);
        assert!(playing.detail.contains("Music playing"), "{}", playing.detail);
        assert_eq!(playing.headline, "Valorant: buy phase (Competitive)");

        let paused = view_for(&cfg, &gate, GameState::BuyPhase, true, true);
        assert!(paused.headline.contains("round in progress"), "{}", paused.headline);
        assert!(paused.detail.contains("Music paused"), "{}", paused.detail);

        // En francais, les memes vues sont traduites.
        crate::i18n::set_lang(crate::i18n::Lang::Fr);
        let playing_fr = view_for(&cfg, &gate, GameState::BuyPhase, true, false);
        assert_eq!(playing_fr.headline, "Valorant : buy phase (Competitive)");
        assert!(playing_fr.detail.contains("La musique joue"));
        let paused_fr = view_for(&cfg, &gate, GameState::BuyPhase, true, true);
        assert_eq!(paused_fr.headline, "Valorant : round en cours (Competitive)");
        assert!(paused_fr.detail.contains("Musique en pause"));

        // Allemand, turc, chinois, russe, espagnol : la vue existe et change.
        for lang in [
            crate::i18n::Lang::De,
            crate::i18n::Lang::Es,
            crate::i18n::Lang::Tr,
            crate::i18n::Lang::Zh,
            crate::i18n::Lang::Ru,
        ] {
            crate::i18n::set_lang(lang);
            let dead = view_for(&cfg, &gate, GameState::LiveDead, true, false);
            assert!(!dead.headline.is_empty() && !dead.detail.is_empty(), "{lang:?}");
            assert!(dead.headline.contains("Competitive"), "{lang:?}: {}", dead.headline);
        }
        crate::i18n::set_lang(crate::i18n::Lang::En);
    }

    fn feed(
        sm: &mut StateMachine,
        emitted: &mut Vec<GameEventKind>,
        state: GameState,
        timer: Option<u32>,
        now: f64,
    ) {
        let action = sm.update(crate::state_machine::RawDetection { state, timer_sec: timer }, now);
        if let Some(kind) = event_kind_for_action(action, sm.current_state()) {
            emitted.push(kind);
        }
    }

    #[test]
    fn end_to_end_state_machine_frames_emit_pause_then_death_resume() {
        // Reproduit le parcours de la machine a etats HUD avec des detections
        // synthetiques : buy phase -> pause a 3 s -> round live -> mort -> round end.
        let cfg = AppConfig::default();
        let mut sm = new_state_machine(&cfg);
        let mut emitted: Vec<GameEventKind> = Vec::new();
        let mut t = 0.0f64;

        // Deux frames de buy phase a 20 s : confirmation, musique toujours libre.
        feed(&mut sm, &mut emitted, GameState::BuyPhase, Some(20), t);
        t += 0.25;
        feed(&mut sm, &mut emitted, GameState::BuyPhase, Some(20), t);
        assert!(emitted.is_empty());

        // Le timer descend jusqu'a 3 s : pause avant le round. (Le detecteur
        // ignore un saut de plus de 4 s entre deux images, on descend donc par
        // paliers credibles.)
        for timer in [16u32, 12, 8, 4, 3] {
            t += 0.5;
            feed(&mut sm, &mut emitted, GameState::BuyPhase, Some(timer), t);
        }
        assert_eq!(emitted, vec![GameEventKind::RoundStarted]);

        // Le round passe live : toujours en pause, aucun nouvel evenement.
        t += 0.25;
        feed(&mut sm, &mut emitted, GameState::LiveAlive, Some(80), t);
        t += 0.25;
        feed(&mut sm, &mut emitted, GameState::LiveAlive, Some(80), t);
        assert_eq!(emitted, vec![GameEventKind::RoundStarted]);

        // Mort : reprise.
        t += 10.0;
        feed(&mut sm, &mut emitted, GameState::LiveDead, None, t);
        t += 0.25;
        feed(&mut sm, &mut emitted, GameState::LiveDead, None, t);
        assert_eq!(emitted, vec![GameEventKind::RoundStarted, GameEventKind::PlayerDied]);

        // Fin du round : rien de plus (deja relance).
        t += 5.0;
        feed(&mut sm, &mut emitted, GameState::RoundEnd, None, t);
        t += 0.25;
        feed(&mut sm, &mut emitted, GameState::RoundEnd, None, t);
        assert_eq!(emitted, vec![GameEventKind::RoundStarted, GameEventKind::PlayerDied]);
    }

    #[test]
    fn round_survived_emits_resume_as_round_ended() {
        let cfg = AppConfig::default();
        let mut sm = new_state_machine(&cfg);
        let mut emitted = Vec::new();
        feed(&mut sm, &mut emitted, GameState::BuyPhase, Some(3), 0.0);
        feed(&mut sm, &mut emitted, GameState::BuyPhase, Some(3), 0.25);
        feed(&mut sm, &mut emitted, GameState::LiveAlive, Some(80), 0.5);
        feed(&mut sm, &mut emitted, GameState::RoundEnd, None, 10.5);
        feed(&mut sm, &mut emitted, GameState::RoundEnd, None, 10.75);
        assert!(emitted.contains(&GameEventKind::RoundStarted));
        assert!(emitted.contains(&GameEventKind::RoundEnded));
        assert!(!emitted.contains(&GameEventKind::PlayerDied));
    }
}
