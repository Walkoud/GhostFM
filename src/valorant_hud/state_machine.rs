#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameState {
    Inactive,
    BuyPhase,
    LiveAlive,
    LiveDead,
    SpikePlantedAlive,
    SpikePlantedDead,
    RoundEnd,
    MenuOverlay,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawDetection {
    pub state: GameState,
    pub timer_sec: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MusicAction {
    None,
    Pause,
    Resume,
}

pub struct StateMachine {
    debounce_frames: u32,
    cooldown_sec: f32,
    pre_pause_sec: u32,
    death_resume_delay_sec: f32,
    keep_paused_while_spectating: bool,
    confirmed_state: GameState,
    pending_state: Option<GameState>,
    pending_count: u32,
    music_paused_desired: bool,
    last_toggle_sec: Option<f64>,
    last_buy_timer_sec: Option<u32>,
    buy_phase_pause_at_sec: Option<f64>,
    death_resume_at_sec: Option<f64>,
    /// Vrai apres une vraie mort (vivant -> mort) tant que le round n'est pas
    /// termine : les images "vivant" du joueur spectate sont ignorees.
    spectating_lock: bool,
    /// Instant de la derniere mise en pause : un RoundEnd juste apres est
    /// impossible (le round vient de commencer) et est ignore.
    last_pause_sec: Option<f64>,
    /// Vrai quand le round en cours a deja ete vu avec un timer > 45 s
    /// (1:39 au debut d'un round). Sert a distinguer un vrai LiveAlive d'un
    /// buy phase dont le bandeau n'a pas ete detecte (timer 0:30..0:01).
    live_round_high_timer: bool,
}

/// Un round ne peut pas se terminer moins de 5 s apres la pause de debut de
/// round (fin du buy phase). Les faux "WON/LOST" detectes pendant la
/// transition buy phase -> round sont ignores.
const ROUND_END_LOCK_SEC: f64 = 5.0;

/// Apres la pause de debut de round, un timer de buy phase qui remonte au-dessus
/// de `pre_pause_sec` dans les 8 s suivantes est une erreur de lecture des
/// chiffres (ex. 0:28 lu 0:03), pas le buy phase du round suivant.
const BUY_PHASE_MISREAD_LOCK_SEC: f64 = 8.0;

/// Chute maximale credible du timer de buy phase entre deux images (le
/// detecteur tourne vers 4 Hz, le timer descend d'environ 1 s par seconde).
const BUY_PHASE_MAX_DROP_SEC: u32 = 4;

impl StateMachine {
    pub fn new(debounce_frames: u32, cooldown_sec: f32, pre_pause_sec: u32) -> Self {
        Self {
            debounce_frames: debounce_frames.max(1),
            cooldown_sec: cooldown_sec.max(0.0),
            pre_pause_sec,
            death_resume_delay_sec: 0.0,
            keep_paused_while_spectating: false,
            confirmed_state: GameState::Inactive,
            pending_state: None,
            pending_count: 0,
            music_paused_desired: false,
            last_toggle_sec: None,
            last_buy_timer_sec: None,
            buy_phase_pause_at_sec: None,
            death_resume_at_sec: None,
            spectating_lock: false,
            last_pause_sec: None,
            live_round_high_timer: false,
        }
    }

    pub fn with_behavior(
        mut self,
        death_resume_delay_sec: f32,
        keep_paused_while_spectating: bool,
    ) -> Self {
        self.death_resume_delay_sec = death_resume_delay_sec.max(0.0);
        self.keep_paused_while_spectating = keep_paused_while_spectating;
        self
    }

    pub fn update(&mut self, mut det: RawDetection, now_sec: f64) -> MusicAction {
        if matches!(det.state, GameState::MenuOverlay | GameState::Unknown) {
            return MusicAction::None;
        }

        // Spectating guard: once the player has died in the round, the HUD
        // shows the spectated teammate's health and the "< SWITCH PLAYER"
        // banner can be missing for a moment, which looks like "alive". Stay
        // dead until the round really ends (RoundEnd, BuyPhase or Inactive) so
        // the music is not paused again while spectating. (A Sage/Clove
        // resurrection is ignored for the same reason until the next round;
        // the HUD cannot reliably tell it apart from spectating.)
        if self.spectating_lock
            && matches!(
                det.state,
                GameState::LiveAlive | GameState::SpikePlantedAlive
            )
        {
            return MusicAction::None;
        }

        // Un "fin de round" juste apres la pause de debut de round est un
        // faux positif de la transition buy phase -> live (bandeau qui
        // apparait/disparait). Le vrai round ne peut pas finir aussi vite.
        if det.state == GameState::RoundEnd
            && self
                .last_pause_sec
                .is_some_and(|t| (now_sec - t) < ROUND_END_LOCK_SEC)
        {
            return MusicAction::None;
        }

        // Lecture de chiffres du timer de buy phase : un saut soudain vers le
        // bas (ex. 0:28 -> 0:03 en une image) est une erreur du detecteur, pas
        // le compte a rebours. On ignore la valeur (timer inconnu) pour ne pas
        // declencher la pause 25 s trop tot.
        if det.state == GameState::BuyPhase && self.confirmed_state == GameState::BuyPhase {
            if let (Some(t), Some(last)) = (det.timer_sec, self.last_buy_timer_sec) {
                if t + BUY_PHASE_MAX_DROP_SEC < last {
                    det.timer_sec = None;
                }
            }
        }

        // Juste apres la pause, un timer de buy phase repasse au-dessus du
        // seuil (meme erreur de lecture, ou faux bandeau) : ne pas relancer la
        // musique, le round vient de commencer.
        if self.music_paused_desired
            && self.confirmed_state == GameState::BuyPhase
            && det.state == GameState::BuyPhase
            && det.timer_sec.is_some_and(|t| t > self.pre_pause_sec)
            && self
                .last_pause_sec
                .is_some_and(|t| (now_sec - t) < BUY_PHASE_MISREAD_LOCK_SEC)
        {
            return MusicAction::None;
        }

        // BuyPhase ambiguity guard: the HUD shows the buy-phase countdown as a
        // 0:30..0:01 timer with the same HP digits as a live round. When the
        // "BUY PHASE" banner fades out, is glared out or is simply missed, the
        // detector reports LiveAlive with that timer. A LiveAlive with a timer
        // <= 45 s is only trusted if this round was already seen live with a
        // timer > 45 s (1:39 at round start) or the confirmed state is already
        // live; otherwise it is the buy phase (or its tail after RoundEnd),
        // and music must keep playing until pre_pause_sec (3 s left).
        if det.state == GameState::LiveAlive && !self.live_round_high_timer {
            if let Some(t) = det.timer_sec {
                let confirmed_live = matches!(
                    self.confirmed_state,
                    GameState::LiveAlive | GameState::SpikePlantedAlive
                );
                let plausible_buy_phase = if confirmed_live {
                    false
                } else if self.confirmed_state == GameState::RoundEnd {
                    // Apres le bandeau WON/LOST le timer du round est fige
                    // <= 6 s ; au-dela c'est le buy phase du round suivant.
                    (7..=45).contains(&t)
                } else {
                    (1..=45).contains(&t)
                };
                if plausible_buy_phase {
                    det = RawDetection {
                        state: GameState::BuyPhase,
                        timer_sec: Some(t),
                    };
                }
            }
        }

        // RoundEnd guard: ignore post-round celebration LiveAlive flickers at low/missing timers.
        if self.confirmed_state == GameState::RoundEnd
            && det.state == GameState::LiveAlive
            && det.timer_sec.is_none_or(|t| t <= 6)
        {
            return MusicAction::None;
        }

        let prev_state = if det.state != self.confirmed_state {
            if self.pending_state == Some(det.state) {
                self.pending_count += 1;
            } else {
                self.pending_state = Some(det.state);
                self.pending_count = 1;
            }

            if self.pending_count < self.debounce_frames {
                return MusicAction::None;
            }

            let prev = self.confirmed_state;
            self.confirmed_state = det.state;
            self.pending_state = None;
            self.pending_count = 0;
            // Seule une vraie mort (vivant -> mort) arme le verrou spectateur.
            // Un "mort" detecte pendant le buy phase (panneau "elimine par"
            // residuel) ne doit pas empecher la pause du round suivant.
            // Le verrou reste arme quand le HUD passe d'un etat mort a l'autre
            // (LiveDead <-> SpikePlantedDead : bombe posee ou explosee).
            let new_is_dead = matches!(
                self.confirmed_state,
                GameState::LiveDead | GameState::SpikePlantedDead
            );
            self.spectating_lock = new_is_dead
                && (self.spectating_lock
                    || matches!(
                        prev,
                        GameState::LiveAlive | GameState::SpikePlantedAlive
                    ));

            // Suit le debut d'un vrai round live (timer > 45 s). Remis a zero
            // a chaque frontiere de round, jamais sur une mort (le round
            // continue pendant que le joueur spectate).
            match self.confirmed_state {
                GameState::LiveAlive if det.timer_sec.is_some_and(|t| t > 45) => {
                    self.live_round_high_timer = true;
                }
                GameState::BuyPhase | GameState::RoundEnd | GameState::Inactive => {
                    self.live_round_high_timer = false;
                }
                _ => {}
            }
            prev
        } else {
            self.pending_state = None;
            self.pending_count = 0;
            self.confirmed_state
        };

        if self.confirmed_state != GameState::BuyPhase {
            self.last_buy_timer_sec = None;
            self.buy_phase_pause_at_sec = None;
        }

        if !matches!(
            self.confirmed_state,
            GameState::LiveDead | GameState::SpikePlantedDead
        ) {
            self.death_resume_at_sec = None;
        }

        let action = self.apply_desired_music_state(prev_state, det, now_sec);
        if action == MusicAction::Pause {
            self.last_pause_sec = Some(now_sec);
        }

        if self.confirmed_state == GameState::BuyPhase {
            if let Some(t) = det.timer_sec {
                self.last_buy_timer_sec = Some(t);
                if !self.music_paused_desired && t > self.pre_pause_sec {
                    self.buy_phase_pause_at_sec =
                        Some(now_sec + (t - self.pre_pause_sec) as f64);
                } else {
                    self.buy_phase_pause_at_sec = None;
                }
            }
        }

        action
    }

    pub fn on_gate_inactive(&mut self, now_sec: f64) -> MusicAction {
        self.confirmed_state = GameState::Inactive;
        self.pending_state = None;
        self.pending_count = 0;
        self.last_buy_timer_sec = None;
        self.buy_phase_pause_at_sec = None;
        self.death_resume_at_sec = None;
        self.spectating_lock = false;
        self.live_round_high_timer = false;

        if self.music_paused_desired {
            self.music_paused_desired = false;
            self.last_toggle_sec = Some(now_sec);
            MusicAction::Resume
        } else {
            MusicAction::None
        }
    }

    pub fn on_unfocused_hold(&mut self) {
        self.pending_state = None;
        self.pending_count = 0;
    }

    pub fn poll_unfocused_hold(&mut self, now_sec: f64) -> MusicAction {
        self.on_unfocused_hold();
        if self.confirmed_state == GameState::BuyPhase
            && !self.music_paused_desired
            && self
                .buy_phase_pause_at_sec
                .is_some_and(|deadline| now_sec >= deadline)
        {
            self.music_paused_desired = true;
            self.last_toggle_sec = Some(now_sec);
            self.last_pause_sec = Some(now_sec);
            self.buy_phase_pause_at_sec = None;
            return MusicAction::Pause;
        }
        MusicAction::None
    }

    pub fn current_state(&self) -> GameState {
        self.confirmed_state
    }

    pub fn is_music_paused_desired(&self) -> bool {
        self.music_paused_desired
    }

    fn desired_paused(&self, det: RawDetection) -> bool {
        match det.state {
            GameState::LiveAlive | GameState::SpikePlantedAlive => true,
            GameState::BuyPhase => match det.timer_sec {
                Some(t) => t <= self.pre_pause_sec,
                None => self.confirmed_state == GameState::BuyPhase && self.music_paused_desired,
            },
            GameState::LiveDead | GameState::SpikePlantedDead => self.keep_paused_while_spectating,
            GameState::Inactive | GameState::RoundEnd => false,
            GameState::MenuOverlay | GameState::Unknown => self.music_paused_desired,
        }
    }

    fn apply_desired_music_state(
        &mut self,
        prev_state: GameState,
        det: RawDetection,
        now_sec: f64,
    ) -> MusicAction {
        let desired = self.desired_paused(det);
        if desired == self.music_paused_desired {
            self.death_resume_at_sec = None;
            return MusicAction::None;
        }

        let is_death_fast_path = matches!(
            (prev_state, self.confirmed_state),
            (
                GameState::LiveAlive | GameState::SpikePlantedAlive,
                GameState::LiveDead | GameState::SpikePlantedDead
            )
        );

        let is_dead_state = matches!(
            self.confirmed_state,
            GameState::LiveDead | GameState::SpikePlantedDead
        );

        // Optional delay before resuming music on death.
        if !desired && is_dead_state && self.death_resume_delay_sec > 0.0 {
            let deadline = *self
                .death_resume_at_sec
                .get_or_insert(now_sec + f64::from(self.death_resume_delay_sec));
            if now_sec < deadline {
                return MusicAction::None;
            }
            self.death_resume_at_sec = None;
            self.music_paused_desired = false;
            self.last_toggle_sec = Some(now_sec);
            return MusicAction::Resume;
        }

        self.death_resume_at_sec = None;

        let cooldown_elapsed = self
            .last_toggle_sec
            .is_none_or(|last| (now_sec - last) >= f64::from(self.cooldown_sec));

        if !is_death_fast_path && !cooldown_elapsed {
            return MusicAction::None;
        }

        self.music_paused_desired = desired;
        self.last_toggle_sec = Some(now_sec);

        if desired {
            MusicAction::Pause
        } else {
            MusicAction::Resume
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn det(state: GameState, timer_sec: Option<u32>) -> RawDetection {
        RawDetection { state, timer_sec }
    }

    #[test]
    fn single_bad_frame_is_ignored_by_debounce() {
        let mut sm = StateMachine::new(2, 1.0, 3);

        // Confirm BuyPhase (playing)
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(20)), 0.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(20)), 0.25), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::BuyPhase);
        assert!(!sm.is_music_paused_desired());

        // Single spurious LiveAlive frame is ignored
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(100)), 0.50), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::BuyPhase);
        assert!(!sm.is_music_paused_desired());

        // Returning to BuyPhase clears pending confirmation
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(19)), 0.75), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(99)), 1.00), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::BuyPhase);

        // Second consecutive LiveAlive frame confirms and pauses
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(99)), 1.25), MusicAction::Pause);
        assert_eq!(sm.current_state(), GameState::LiveAlive);
        assert!(sm.is_music_paused_desired());
    }

    #[test]
    fn buy_phase_pre_pause_triggers_at_3_seconds() {
        let mut sm = StateMachine::new(2, 1.0, 3);

        // Confirm BuyPhase with timer > 3
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(10)), 0.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(9)), 0.25), MusicAction::None);
        assert!(!sm.is_music_paused_desired());
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(5)), 1.0), MusicAction::None);

        // Reaching timer == 3 while confirmed in BuyPhase pauses immediately
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(3)), 2.25), MusicAction::Pause);
        assert_eq!(sm.current_state(), GameState::BuyPhase);
        assert!(sm.is_music_paused_desired());

        // Entering BuyPhase already at timer <= 3 pauses on confirmation frame
        let mut sm2 = StateMachine::new(2, 1.0, 3);
        assert_eq!(sm2.update(det(GameState::BuyPhase, Some(2)), 0.0), MusicAction::None);
        assert_eq!(sm2.update(det(GameState::BuyPhase, Some(2)), 0.25), MusicAction::Pause);
        assert_eq!(sm2.current_state(), GameState::BuyPhase);
        assert!(sm2.is_music_paused_desired());
    }

    #[test]
    fn buy_phase_pre_pause_stays_latched_when_timer_temporarily_none() {
        let mut sm = StateMachine::new(2, 1.0, 3);

        // Confirm BuyPhase and pre-pause at 3s
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(5)), 0.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(4)), 0.25), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(3)), 2.0), MusicAction::Pause);
        assert!(sm.is_music_paused_desired());

        // Timer briefly becomes unreadable (e.g. bright sky behind 0:01) -> stays paused
        assert_eq!(sm.update(det(GameState::BuyPhase, None), 4.0), MusicAction::None);
        assert!(sm.is_music_paused_desired());

        // A timer jump back above pre_pause_sec right after the pause is a
        // digit misread (e.g. 0:28 read as 0:03) or a flicker: stay paused.
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(29)), 6.0), MusicAction::None);
        assert!(sm.is_music_paused_desired());

        // A real next buy phase comes much later (round lasted > 8 s): resume.
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(29)), 12.0), MusicAction::Resume);
        assert!(!sm.is_music_paused_desired());
    }

    #[test]
    fn buy_phase_timer_read_28_as_03_does_not_pause_then_resume() {
        // Cas reel 17:18:48 : buy phase a 0:28 lue 0:03 -> pause, puis 0:28
        // relue correctement 4 s plus tard -> reprise "fin du round".
        let mut sm = StateMachine::new(2, 1.0, 3);

        assert_eq!(sm.update(det(GameState::BuyPhase, Some(31)), 0.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(30)), 0.25), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(29)), 0.5), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::BuyPhase);
        assert_eq!(sm.last_buy_timer_sec, Some(29));

        // Saut 0:29 -> 0:03 en une image : erreur de lecture, aucune pause.
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(3)), 0.75), MusicAction::None);
        assert!(!sm.is_music_paused_desired());
        assert_eq!(sm.last_buy_timer_sec, Some(29));

        // La lecture correcte revient : 0:28, 0:27...
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(28)), 1.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(27)), 1.25), MusicAction::None);
        assert_eq!(sm.last_buy_timer_sec, Some(27));
        assert!(!sm.is_music_paused_desired());

        // Le compte a rebours continue normalement jusqu'a 3 s.
        let mut t = 1.25;
        let mut timer = 27u32;
        while timer > 4 {
            timer -= 1;
            t += 0.25;
            assert_eq!(sm.update(det(GameState::BuyPhase, Some(timer)), t), MusicAction::None);
        }
        t += 0.25;
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(3)), t), MusicAction::Pause);
        assert!(sm.is_music_paused_desired());

        // Le round demarre : la musique reste en pause.
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(99)), t + 0.25), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(99)), t + 0.5), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::LiveAlive);
        assert!(sm.is_music_paused_desired());
    }

    #[test]
    fn menu_overlay_and_unfocused_hold_never_toggle_music() {
        let mut sm = StateMachine::new(2, 1.0, 3);

        // Pause in LiveAlive
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(90)), 0.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(90)), 0.25), MusicAction::Pause);
        assert!(sm.is_music_paused_desired());

        // MenuOverlay and Unknown hold paused state and don't change confirmed state
        assert_eq!(sm.update(det(GameState::MenuOverlay, None), 1.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::MenuOverlay, None), 1.25), MusicAction::None);
        assert_eq!(sm.update(det(GameState::Unknown, None), 1.5), MusicAction::None);
        assert_eq!(sm.update(det(GameState::Unknown, None), 1.75), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::LiveAlive);
        assert!(sm.is_music_paused_desired());

        // Pending frame before alt-tab is cleared by on_unfocused_hold
        assert_eq!(sm.update(det(GameState::RoundEnd, None), 2.0), MusicAction::None);
        sm.on_unfocused_hold();
        assert_eq!(sm.current_state(), GameState::LiveAlive);
        assert!(sm.is_music_paused_desired());
        // Single RoundEnd after refocus must not combine with pre-alt-tab frame
        assert_eq!(sm.update(det(GameState::RoundEnd, None), 5.0), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::LiveAlive);
        assert!(sm.is_music_paused_desired());

        // While playing in BuyPhase, MenuOverlay/Unknown/unfocused hold stay playing
        let mut sm_playing = StateMachine::new(2, 1.0, 3);
        assert_eq!(sm_playing.update(det(GameState::BuyPhase, Some(20)), 0.0), MusicAction::None);
        assert_eq!(sm_playing.update(det(GameState::BuyPhase, Some(20)), 0.25), MusicAction::None);
        assert_eq!(sm_playing.update(det(GameState::MenuOverlay, None), 0.5), MusicAction::None);
        assert_eq!(sm_playing.update(det(GameState::Unknown, None), 0.75), MusicAction::None);
        sm_playing.on_unfocused_hold();
        assert_eq!(sm_playing.current_state(), GameState::BuyPhase);
        assert!(!sm_playing.is_music_paused_desired());
    }

    #[test]
    fn death_bypasses_cooldown_for_fast_resume() {
        let mut sm = StateMachine::new(2, 1.0, 3);

        // Pause at t = 10.0
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(99)), 9.75), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(99)), 10.0), MusicAction::Pause);
        assert!(sm.is_music_paused_desired());

        // Die within 1.0s cooldown (t = 10.25, 10.50) -> fast-path bypasses cooldown
        assert_eq!(sm.update(det(GameState::LiveDead, Some(98)), 10.25), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveDead, Some(98)), 10.50), MusicAction::Resume);
        assert_eq!(sm.current_state(), GameState::LiveDead);
        assert!(!sm.is_music_paused_desired());

        // Also works for SpikePlantedAlive -> SpikePlantedDead
        let mut sm_spike = StateMachine::new(2, 1.0, 3);
        assert_eq!(
            sm_spike.update(det(GameState::SpikePlantedAlive, None), 20.0),
            MusicAction::None
        );
        assert_eq!(
            sm_spike.update(det(GameState::SpikePlantedAlive, None), 20.25),
            MusicAction::Pause
        );
        assert_eq!(
            sm_spike.update(det(GameState::SpikePlantedDead, None), 20.50),
            MusicAction::None
        );
        assert_eq!(
            sm_spike.update(det(GameState::SpikePlantedDead, None), 20.75),
            MusicAction::Resume
        );
        assert_eq!(sm_spike.current_state(), GameState::SpikePlantedDead);
        assert!(!sm_spike.is_music_paused_desired());
    }

    #[test]
    fn spectating_alive_frames_after_death_do_not_re_pause_until_round_end() {
        let mut sm = StateMachine::new(2, 1.0, 3);

        // Alive (paused) -> Dead (resumed)
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(60)), 0.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(60)), 0.25), MusicAction::Pause);
        assert_eq!(sm.update(det(GameState::LiveDead, Some(59)), 1.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveDead, Some(59)), 1.25), MusicAction::Resume);
        assert!(!sm.is_music_paused_desired());

        // Spectating a living teammate: the HUD looks "alive" for seconds.
        // Music must stay resumed, whatever the timer or the spike state.
        for (i, t) in [2.0, 3.5, 5.0, 10.0, 30.0].into_iter().enumerate() {
            let timer = 58 - i as u32 * 5;
            assert_eq!(sm.update(det(GameState::LiveAlive, Some(timer)), t), MusicAction::None);
            assert_eq!(sm.update(det(GameState::LiveAlive, Some(timer)), t + 0.25), MusicAction::None);
            assert_eq!(sm.current_state(), GameState::LiveDead);
            assert!(!sm.is_music_paused_desired());
            assert_eq!(sm.update(det(GameState::SpikePlantedAlive, None), t + 0.5), MusicAction::None);
            assert_eq!(sm.update(det(GameState::SpikePlantedAlive, None), t + 0.75), MusicAction::None);
            assert_eq!(sm.current_state(), GameState::LiveDead);
        }

        // Real round end -> stays resumed, state becomes RoundEnd.
        assert_eq!(sm.update(det(GameState::RoundEnd, None), 40.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::RoundEnd, None), 40.25), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::RoundEnd);
        assert!(!sm.is_music_paused_desired());

        // Next round buy phase: normal pre-pause at 3 s.
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(10)), 50.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(10)), 50.25), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::BuyPhase);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(6)), 53.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(5)), 54.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(4)), 55.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(3)), 57.0), MusicAction::Pause);
        assert!(sm.is_music_paused_desired());
    }

    #[test]
    fn spike_planted_dead_then_spectating_alive_stays_resumed() {
        let mut sm = StateMachine::new(2, 1.0, 3);
        assert_eq!(sm.update(det(GameState::SpikePlantedAlive, None), 20.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::SpikePlantedAlive, None), 20.25), MusicAction::Pause);
        assert_eq!(sm.update(det(GameState::SpikePlantedDead, None), 21.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::SpikePlantedDead, None), 21.25), MusicAction::Resume);
        assert!(!sm.is_music_paused_desired());

        // The dead player spectates a living teammate: spectator banner
        // missed + teammate HP digits -> detector says SpikePlantedAlive.
        assert_eq!(sm.update(det(GameState::SpikePlantedAlive, None), 23.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::SpikePlantedAlive, None), 23.25), MusicAction::None);
        assert_eq!(sm.update(det(GameState::SpikePlantedAlive, None), 23.5), MusicAction::None);
        assert_eq!(sm.update(det(GameState::SpikePlantedAlive, None), 23.75), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::SpikePlantedDead);
        assert!(!sm.is_music_paused_desired());

        // Same with the plain live HUD of the spectated teammate.
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(30)), 24.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(30)), 24.25), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::SpikePlantedDead);
        assert!(!sm.is_music_paused_desired());

        // The spike explodes / round ends -> RoundEnd.
        assert_eq!(sm.update(det(GameState::RoundEnd, None), 30.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::RoundEnd, None), 30.25), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::RoundEnd);
        assert!(!sm.is_music_paused_desired());
    }

    #[test]
    fn gate_inactive_resumes_only_if_paused() {
        let mut sm = StateMachine::new(2, 1.0, 3);

        // When not paused, gate inactive returns None
        assert_eq!(sm.on_gate_inactive(1.0), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::Inactive);
        assert!(!sm.is_music_paused_desired());

        // Pause in LiveAlive, then leave gate
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(80)), 2.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(80)), 2.25), MusicAction::Pause);
        assert!(sm.is_music_paused_desired());

        assert_eq!(sm.on_gate_inactive(2.5), MusicAction::Resume);
        assert_eq!(sm.current_state(), GameState::Inactive);
        assert!(!sm.is_music_paused_desired());

        // Calling again returns None
        assert_eq!(sm.on_gate_inactive(3.0), MusicAction::None);
    }

    #[test]
    fn buy_phase_ignores_live_alive_while_countdown_timer_still_running() {
        let mut sm = StateMachine::new(2, 1.0, 3);

        // Confirm BuyPhase at 12s
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(12)), 0.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(12)), 0.25), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::BuyPhase);
        assert!(!sm.is_music_paused_desired());

        // BUY PHASE banner fades out while countdown timer is still running -> treated as BuyPhase
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(11)), 1.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(10)), 2.0), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::BuyPhase);
        assert!(!sm.is_music_paused_desired());

        // Reaches pre_pause_sec (3s) while still misclassified as LiveAlive -> pauses right on schedule
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(3)), 9.0), MusicAction::Pause);
        assert_eq!(sm.current_state(), GameState::BuyPhase);
        assert!(sm.is_music_paused_desired());

        // Round starts (clock jumps up to 99s) -> cleanly transitions to LiveAlive
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(99)), 12.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(99)), 12.25), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::LiveAlive);
        assert!(sm.is_music_paused_desired());
    }

    #[test]
    fn round_end_ignores_celebration_live_alive_flicker_at_low_timer() {
        let mut sm = StateMachine::new(2, 1.0, 3);

        // Confirm RoundEnd
        assert_eq!(sm.update(det(GameState::RoundEnd, None), 0.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::RoundEnd, None), 0.25), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::RoundEnd);
        assert!(!sm.is_music_paused_desired());

        // Post-round celebration LiveAlive flicker with low or missing timer is ignored
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(2)), 0.5), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(2)), 0.75), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, None), 1.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, None), 1.25), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::RoundEnd);
        assert!(!sm.is_music_paused_desired());
    }

    #[test]
    fn alt_tab_during_buy_phase_auto_pauses_when_countdown_expires() {
        let mut sm = StateMachine::new(2, 1.0, 3);

        // Confirm BuyPhase at t=10.0 with timer=12 (pre_pause deadline = 10.0 + (12 - 3) = 19.0)
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(12)), 9.75), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(12)), 10.0), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::BuyPhase);
        assert!(!sm.is_music_paused_desired());

        // Alt-tabbed before deadline -> holds
        assert_eq!(sm.poll_unfocused_hold(15.0), MusicAction::None);
        assert!(!sm.is_music_paused_desired());

        // At deadline -> auto-pauses
        assert_eq!(sm.poll_unfocused_hold(19.0), MusicAction::Pause);
        assert!(sm.is_music_paused_desired());

        // Subsequent polls do not re-trigger
        assert_eq!(sm.poll_unfocused_hold(20.0), MusicAction::None);
    }

    #[test]
    fn alt_tab_while_dead_or_live_still_holds_without_toggling() {
        let mut sm = StateMachine::new(2, 1.0, 3);

        // Confirm LiveAlive (paused)
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(80)), 0.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(80)), 0.25), MusicAction::Pause);
        assert!(sm.is_music_paused_desired());
        assert_eq!(sm.poll_unfocused_hold(10.0), MusicAction::None);
        assert!(sm.is_music_paused_desired());

        // Confirm LiveDead (playing)
        assert_eq!(sm.update(det(GameState::LiveDead, Some(70)), 11.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveDead, Some(70)), 11.25), MusicAction::Resume);
        assert!(!sm.is_music_paused_desired());
        assert_eq!(sm.poll_unfocused_hold(100.0), MusicAction::None);
        assert!(!sm.is_music_paused_desired());
    }

    #[test]
    fn keep_paused_while_spectating_holds_pause_until_round_end() {
        let mut sm = StateMachine::new(2, 1.0, 3).with_behavior(0.0, true);

        // Confirm LiveAlive -> Pause
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(80)), 0.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(80)), 0.25), MusicAction::Pause);
        assert!(sm.is_music_paused_desired());

        // Die -> stays paused while spectating
        assert_eq!(sm.update(det(GameState::LiveDead, Some(70)), 1.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveDead, Some(70)), 1.25), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::LiveDead);
        assert!(sm.is_music_paused_desired());

        // RoundEnd (bien apres le debut du round) -> resumes
        assert_eq!(sm.update(det(GameState::RoundEnd, None), 30.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::RoundEnd, None), 30.25), MusicAction::Resume);
        assert!(!sm.is_music_paused_desired());
    }

    #[test]
    fn dead_state_flip_keeps_spectating_lock() {
        let mut sm = StateMachine::new(2, 1.0, 3);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(80)), 0.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(80)), 0.25), MusicAction::Pause);
        assert_eq!(sm.update(det(GameState::LiveDead, Some(79)), 2.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveDead, Some(79)), 2.25), MusicAction::Resume);
        assert!(sm.spectating_lock);

        // Bombe posee pendant que le joueur est mort : LiveDead -> SpikePlantedDead.
        // Le verrou doit rester arme (avant correction il sautait ici).
        assert_eq!(sm.update(det(GameState::SpikePlantedDead, None), 3.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::SpikePlantedDead, None), 3.25), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::SpikePlantedDead);
        assert!(sm.spectating_lock);

        // Spectateur d'un coequipier vivant a 0:28 : le HUD dit LiveAlive,
        // la musique ne doit pas repartir en pause.
        for i in 0..4 {
            let t = 5.0 + i as f64 * 0.25;
            assert_eq!(sm.update(det(GameState::LiveAlive, Some(28)), t), MusicAction::None);
            assert!(!sm.is_music_paused_desired());
        }
        // Et si le HUD repasse en SpikePlantedDead puis LiveDead, toujours rien.
        assert_eq!(sm.update(det(GameState::SpikePlantedDead, None), 6.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::SpikePlantedDead, None), 6.25), MusicAction::None);
        assert!(sm.spectating_lock);
        assert_eq!(sm.update(det(GameState::LiveDead, Some(5)), 7.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveDead, Some(5)), 7.25), MusicAction::None);
        assert!(sm.spectating_lock);
        assert!(!sm.is_music_paused_desired());

        // Vraie fin de round : RoundEnd, plus de verrou.
        assert_eq!(sm.update(det(GameState::RoundEnd, None), 8.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::RoundEnd, None), 8.25), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::RoundEnd);
        assert!(!sm.spectating_lock);

        // Buy phase du round suivant : pause normale a 3 s.
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(10)), 20.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(10)), 20.25), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(6)), 23.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(5)), 24.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(4)), 25.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(3)), 27.0), MusicAction::Pause);
        assert!(sm.is_music_paused_desired());
    }

    #[test]
    fn false_live_alive_during_buy_phase_after_death_does_not_pause() {
        // Cas reel 17:15:55 : apres une mort, le bandeau BUY PHASE n'est pas
        // vu une frame -> LiveAlive/24 -> pause 20 s trop tot, puis
        // BuyPhase/23 -> reprise. Le verrou spectateur doit l'empecher.
        let mut sm = StateMachine::new(2, 1.0, 3);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(80)), 10.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(80)), 10.25), MusicAction::Pause);
        assert_eq!(sm.update(det(GameState::LiveDead, Some(79)), 12.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveDead, Some(79)), 12.25), MusicAction::Resume);
        // Mort -> SpikePlantedDead (bombe posee) : le verrou doit tenir.
        assert_eq!(sm.update(det(GameState::SpikePlantedDead, None), 14.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::SpikePlantedDead, None), 14.25), MusicAction::None);
        assert!(sm.spectating_lock);

        // Fin de round passee, buy phase a 0:24 mal lue en LiveAlive : ignoree.
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(24)), 40.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(24)), 40.25), MusicAction::None);
        assert!(!sm.is_music_paused_desired());
        assert_eq!(sm.current_state(), GameState::SpikePlantedDead);

        // Le bandeau BUY PHASE revient a 0:23 : etat BuyPhase, musique joue.
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(23)), 41.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(23)), 41.25), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::BuyPhase);
        assert!(!sm.spectating_lock);
        assert!(!sm.is_music_paused_desired());

        // Le compte a rebours descend normalement jusqu'a 3 s.
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(19)), 42.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(15)), 43.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(11)), 44.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(7)), 45.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(6)), 46.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(5)), 47.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(4)), 48.0), MusicAction::None);
        // Pause au bon moment : 3 s avant la fin du buy phase.
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(3)), 61.0), MusicAction::Pause);
        assert!(sm.is_music_paused_desired());
    }

    #[test]
    fn buy_phase_with_missed_banner_is_not_a_round_start() {
        // Cas reel 17:27:58 : apres une mort + fin de round, le bandeau
        // BUY PHASE n'est pas vu -> raw LiveAlive/20 -> pause 20 s trop tot.
        let mut sm = StateMachine::new(2, 1.0, 3);

        // Round live, pause.
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(90)), 0.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(90)), 0.25), MusicAction::Pause);
        assert_eq!(sm.update(det(GameState::SpikePlantedAlive, None), 10.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::SpikePlantedAlive, None), 10.25), MusicAction::None);
        // Mort : reprise, verrou spectateur.
        assert_eq!(sm.update(det(GameState::SpikePlantedDead, None), 20.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::SpikePlantedDead, None), 20.25), MusicAction::Resume);
        assert!(sm.spectating_lock);
        // Fin de round.
        assert_eq!(sm.update(det(GameState::RoundEnd, None), 35.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::RoundEnd, None), 35.25), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::RoundEnd);
        assert!(!sm.live_round_high_timer);

        // Buy phase du round suivant, bandeau BUY PHASE non detecte :
        // LiveAlive/20 fait 20 s -> doit etre lu comme BuyPhase/20.
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(20)), 41.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(20)), 41.25), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::BuyPhase);
        assert!(!sm.is_music_paused_desired());
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(19)), 42.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(18)), 43.0), MusicAction::None);
        assert!(!sm.is_music_paused_desired());

        // Le bandeau revient a 0:15 : aucun evenement, la musique joue toujours.
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(15)), 46.0), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::BuyPhase);
        assert!(!sm.is_music_paused_desired());

        // La pause arrive au bon moment : 3 s avant la fin du buy phase.
        for (timer, t) in [(11u32, 50.0), (7, 54.0), (6, 55.0), (5, 56.0), (4, 57.0)] {
            assert_eq!(sm.update(det(GameState::BuyPhase, Some(timer)), t), MusicAction::None);
        }
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(3)), 58.0), MusicAction::Pause);
        assert!(sm.is_music_paused_desired());

        // Debut du round : la musique reste en pause.
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(99)), 59.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(99)), 59.25), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::LiveAlive);
        assert!(sm.live_round_high_timer);
        assert!(sm.is_music_paused_desired());
    }

    #[test]
    fn live_alive_with_low_timer_during_live_round_stays_live() {
        // Un vrai LiveAlive a 0:20 (fin de round) ne doit pas etre pris pour
        // un buy phase quand le round a ete vu demarrer a 1:30.
        let mut sm = StateMachine::new(2, 1.0, 3);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(90)), 0.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(90)), 0.25), MusicAction::Pause);
        // Le timer descend sous 45 s (0:30) : toujours le meme round live.
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(30)), 30.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(30)), 30.25), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::LiveAlive);
        assert!(sm.live_round_high_timer);
        assert!(!sm.spectating_lock);

        // Mort a 0:20 -> reprise, verrou.
        assert_eq!(sm.update(det(GameState::LiveDead, Some(20)), 5.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveDead, Some(20)), 5.25), MusicAction::Resume);
        // Spectateur : HUD "vivant" a 0:18 -> ignore, la musique continue.
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(18)), 7.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(18)), 7.25), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::LiveDead);
        assert!(!sm.is_music_paused_desired());
    }

    #[test]
    fn false_round_end_right_after_pause_is_ignored() {
        let mut sm = StateMachine::new(2, 1.0, 3);

        // Buy phase countdown reaches 3 s -> pause.
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(5)), 0.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(5)), 0.25), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(3)), 2.0), MusicAction::Pause);
        assert!(sm.is_music_paused_desired());

        // 1 s later the HUD transition buy phase -> live is misread as the
        // WON/LOST banner: must NOT resume.
        assert_eq!(sm.update(det(GameState::RoundEnd, None), 3.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::RoundEnd, Some(2)), 3.25), MusicAction::None);
        assert_eq!(sm.update(det(GameState::RoundEnd, None), 3.5), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::BuyPhase);
        assert!(sm.is_music_paused_desired());

        // Round really starts: stays paused.
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(99)), 4.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(99)), 4.25), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::LiveAlive);
        assert!(sm.is_music_paused_desired());

        // Player survives; real round end 40 s later -> resumes.
        assert_eq!(sm.update(det(GameState::RoundEnd, None), 40.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::RoundEnd, None), 40.25), MusicAction::Resume);
        assert!(!sm.is_music_paused_desired());
    }

    #[test]
    fn false_dead_during_buy_phase_does_not_block_the_round_pause() {
        let mut sm = StateMachine::new(2, 1.0, 3);

        // Real capture: in the last seconds of the buy phase the leftover
        // "killed by" panel makes the detector say LiveDead, then LiveAlive.
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(7)), 0.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::BuyPhase, Some(6)), 0.25), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveDead, Some(4)), 0.5), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveDead, Some(3)), 0.75), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::LiveDead);
        assert!(!sm.spectating_lock);

        // The round is about to start (LiveAlive, 2 s -> BuyPhase/2, pas de
        // bandeau mais timer <= 3 s) : la pause doit avoir lieu.
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(2)), 1.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(2)), 1.25), MusicAction::Pause);
        assert_eq!(sm.current_state(), GameState::BuyPhase);
        assert!(sm.is_music_paused_desired());
    }

    #[test]
    fn real_death_then_false_alive_then_real_round_end() {
        let mut sm = StateMachine::new(2, 1.0, 3);

        // Round live, paused.
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(80)), 10.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(80)), 10.25), MusicAction::Pause);

        // Player dies: resumed, spectating lock armed.
        assert_eq!(sm.update(det(GameState::LiveDead, Some(79)), 12.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveDead, Some(79)), 12.25), MusicAction::Resume);
        assert!(sm.spectating_lock);

        // Spectating a living teammate: HUD looks alive, music stays resumed.
        for i in 0..6 {
            let t = 14.0 + i as f64 * 0.25;
            assert_eq!(sm.update(det(GameState::LiveAlive, Some(70 - i as u32)), t), MusicAction::None);
            assert_eq!(sm.current_state(), GameState::LiveDead);
            assert!(!sm.is_music_paused_desired());
        }

        // Real round end 30 s later -> RoundEnd confirmed, lock released.
        assert_eq!(sm.update(det(GameState::RoundEnd, None), 45.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::RoundEnd, None), 45.25), MusicAction::None);
        assert_eq!(sm.current_state(), GameState::RoundEnd);
        assert!(!sm.spectating_lock);
        assert!(!sm.is_music_paused_desired());
    }

    #[test]
    fn death_resume_delay_waits_before_resuming() {
        let mut sm = StateMachine::new(2, 1.0, 3).with_behavior(1.0, false);

        // Confirm LiveAlive -> Pause
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(80)), 0.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveAlive, Some(80)), 0.25), MusicAction::Pause);
        assert!(sm.is_music_paused_desired());

        // Die at t=2.25 -> schedules resume for t=3.25
        assert_eq!(sm.update(det(GameState::LiveDead, Some(70)), 2.0), MusicAction::None);
        assert_eq!(sm.update(det(GameState::LiveDead, Some(70)), 2.25), MusicAction::None);
        assert!(sm.is_music_paused_desired());

        // Before deadline -> still paused
        assert_eq!(sm.update(det(GameState::LiveDead, Some(69)), 3.0), MusicAction::None);
        assert!(sm.is_music_paused_desired());

        // At/after deadline -> resumes
        assert_eq!(sm.update(det(GameState::LiveDead, Some(69)), 3.25), MusicAction::Resume);
        assert!(!sm.is_music_paused_desired());
    }
}
