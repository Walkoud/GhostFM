//! Coeur metier : machine a etats independante du jeu et du lecteur media.
//!
//! Les adaptateurs de jeu emettent des `GameEvent` simples. Le moteur decide
//! s'il faut mettre la musique en pause ou la relancer, puis delegue l'action
//! au `MediaController`. Ajouter un jeu = ajouter un adaptateur qui produit
//! ces memes evenements.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GameId {
    Valorant,
    Cs2,
    Test,
}

impl GameId {
    pub fn label(self) -> &'static str {
        match self {
            GameId::Valorant => "Valorant",
            GameId::Cs2 => "CS2",
            GameId::Test => "Test",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameEventKind {
    /// Le round est lance (ou la musique doit deja etre en pause).
    RoundStarted,
    /// Le joueur local est mort.
    PlayerDied,
    /// Le round est termine (le joueur etait encore en vie).
    RoundEnded,
    /// Le jeu a quitte la partie (menu, retour bureau, timeout GSI...).
    GameInactive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameEvent {
    pub game: GameId,
    pub kind: GameEventKind,
}

impl GameEvent {
    pub fn new(game: GameId, kind: GameEventKind) -> Self {
        Self { game, kind }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    InRound,
    Dead,
    RoundEnded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Action,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLine {
    pub source: &'static str,
    pub level: LogLevel,
    pub text: String,
}

impl LogLine {
    pub fn info(source: &'static str, text: impl Into<String>) -> Self {
        Self { source, level: LogLevel::Info, text: text.into() }
    }
    pub fn action(source: &'static str, text: impl Into<String>) -> Self {
        Self { source, level: LogLevel::Action, text: text.into() }
    }
    pub fn warning(source: &'static str, text: impl Into<String>) -> Self {
        Self { source, level: LogLevel::Warning, text: text.into() }
    }
    pub fn error(source: &'static str, text: impl Into<String>) -> Self {
        Self { source, level: LogLevel::Error, text: text.into() }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MediaResult {
    /// Sessions effectivement pausees ou relancees (libelles lisibles).
    pub labels: Vec<String>,
    /// Explication optionnelle, par exemple "une autre musique joue deja".
    pub note: Option<String>,
}

/// Controleur multimedia. L'implementation Windows pilote GSMTC ; les tests
/// utilisent un faux controleur en memoire.
pub trait MediaController {
    /// Met en pause toutes les sessions Windows actuellement en lecture.
    fn pause_playing(&mut self) -> anyhow::Result<MediaResult>;
    /// Relance uniquement les sessions que ce controleur a mises en pause.
    fn resume_paused(&mut self) -> anyhow::Result<MediaResult>;
    /// Vrai si le controleur garde au moins une session en pause.
    fn is_holding(&self) -> bool;
    /// Libelles des sessions actuellement retenues en pause.
    fn paused_labels(&self) -> Vec<String>;
    /// Relance une session musique qui etait deja en pause avant le round
    /// (quand `pause_playing` n'a rien eu a mettre en pause lui-meme).
    fn resume_fallback(&mut self) -> anyhow::Result<MediaResult> {
        Ok(MediaResult::default())
    }
    /// Oublie la session de secours (fin de round sans mort, jeu quitte...).
    fn clear_fallback(&mut self) {}
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineSnapshot {
    pub master_enabled: bool,
    pub valorant_enabled: bool,
    pub cs2_enabled: bool,
    pub active_game: Option<GameId>,
    pub phase: Phase,
    pub holding_media: bool,
    pub paused_labels: Vec<String>,
    pub last_action: String,
}

pub struct AutomationEngine {
    master_enabled: bool,
    valorant_enabled: bool,
    cs2_enabled: bool,
    active_game: Option<GameId>,
    phase: Phase,
    last_action: String,
    media: Box<dyn MediaController>,
}

impl AutomationEngine {
    pub fn new(
        master_enabled: bool,
        valorant_enabled: bool,
        cs2_enabled: bool,
        media: Box<dyn MediaController>,
    ) -> Self {
        Self {
            master_enabled,
            valorant_enabled,
            cs2_enabled,
            active_game: None,
            phase: Phase::Idle,
            last_action: String::new(),
            media,
        }
    }

    pub fn snapshot(&self) -> EngineSnapshot {
        EngineSnapshot {
            master_enabled: self.master_enabled,
            valorant_enabled: self.valorant_enabled,
            cs2_enabled: self.cs2_enabled,
            active_game: self.active_game,
            phase: self.phase,
            holding_media: self.media.is_holding(),
            paused_labels: self.media.paused_labels(),
            last_action: self.last_action.clone(),
        }
    }

    fn game_enabled(&self, game: GameId) -> bool {
        match game {
            GameId::Test => true,
            GameId::Valorant => self.master_enabled && self.valorant_enabled,
            GameId::Cs2 => self.master_enabled && self.cs2_enabled,
        }
    }

    fn set_game_flag(&mut self, game: GameId, enabled: bool) {
        match game {
            GameId::Valorant => self.valorant_enabled = enabled,
            GameId::Cs2 => self.cs2_enabled = enabled,
            GameId::Test => {}
        }
    }

    /// Point d'entree unique pour les evenements de jeu.
    pub fn handle_event(&mut self, event: GameEvent) -> Vec<LogLine> {
        if !self.game_enabled(event.game) {
            return Vec::new();
        }
        match event.kind {
            GameEventKind::RoundStarted => self.on_round_started(event.game),
            GameEventKind::PlayerDied => self.on_player_died(event.game),
            GameEventKind::RoundEnded => self.on_round_ended(event.game),
            GameEventKind::GameInactive => self.on_game_inactive(event.game),
        }
    }

    fn on_round_started(&mut self, game: GameId) -> Vec<LogLine> {
        let game_label = game.label();

        // Deja dans ce round (ou revive detecte comme un nouveau depart) :
        // on ne remet pas une seconde pause.
        if self.active_game == Some(game) && self.phase == Phase::InRound {
            return Vec::new();
        }
        // Un autre jeu est deja en round actif : on l'ignore pour ne pas melanger
        // deux sources de verite.
        if let Some(active) = self.active_game {
            if active != game && self.phase == Phase::InRound {
                return Vec::new();
            }
        }

        let previous_phase = self.phase;
        self.active_game = Some(game);
        self.phase = Phase::InRound;

        if self.media.is_holding() {
            self.last_action = format!("{game_label} : musique deja en pause");
            let mut logs = Vec::new();
            if previous_phase == Phase::Dead {
                logs.push(LogLine::info("Moteur", format!("{game_label} : revive / round relance, musique deja en pause")));
            }
            return logs;
        }

        match self.media.pause_playing() {
            Ok(result) if !result.labels.is_empty() => {
                let names = result.labels.join(", ");
                self.last_action = format!("Pause : {names}");
                vec![LogLine::action("Moteur", format!("{game_label} : round lance -> musique en pause ({names})"))]
            }
            Ok(_) => {
                self.last_action = format!("{game_label} : aucune musique en lecture");
                vec![LogLine::info("Moteur", format!("{game_label} : round lance, aucune musique en lecture"))]
            }
            Err(error) => {
                self.last_action = "Echec de la mise en pause".to_string();
                vec![LogLine::error("Moteur", format!("{game_label} : impossible de mettre la musique en pause : {error}"))]
            }
        }
    }

    fn on_player_died(&mut self, game: GameId) -> Vec<LogLine> {
        if self.active_game != Some(game) || self.phase == Phase::Dead || self.phase == Phase::Idle {
            return Vec::new();
        }
        self.phase = Phase::Dead;

        if self.media.is_holding() {
            return self.resume_holding(&format!("{} : mort -> musique relancee", game.label()), LogLevel::Action);
        }

        // Rien n'a ete mis en pause par l'outil (la musique etait deja en
        // pause avant le round) : on relance quand meme la session en pause.
        let context = format!("{} : mort -> musique relancee", game.label());
        let (started, logs) = self.try_resume_fallback(&context);
        if started || !logs.is_empty() {
            return logs;
        }
        self.last_action = format!("{} : mort, musique deja libre", game.label());
        vec![LogLine::info("Moteur", format!("{} : mort, aucune musique n'etait en pause", game.label()))]
    }

    fn on_round_ended(&mut self, game: GameId) -> Vec<LogLine> {
        if self.active_game != Some(game) || self.phase == Phase::Idle || self.phase == Phase::RoundEnded {
            return Vec::new();
        }
        let previous = self.phase;
        self.phase = Phase::RoundEnded;

        if self.media.is_holding() {
            return self.resume_holding(
                &format!("{} : fin du round (survivant) -> musique relancee", game.label()),
                LogLevel::Action,
            );
        }
        let context = format!("{} : fin du round (survivant) -> musique relancee", game.label());
        let (started, logs) = self.try_resume_fallback(&context);
        if started || !logs.is_empty() {
            return logs;
        }
        if previous == Phase::InRound {
            self.last_action = format!("{} : round termine, musique deja libre", game.label());
            vec![LogLine::info("Moteur", format!("{} : fin du round, aucune musique n'etait en pause", game.label()))]
        } else {
            Vec::new()
        }
    }

    fn on_game_inactive(&mut self, game: GameId) -> Vec<LogLine> {
        if self.active_game != Some(game) {
            return Vec::new();
        }
        let previous = self.phase;
        self.active_game = None;
        self.phase = Phase::Idle;

        if self.media.is_holding() {
            return self.resume_holding(&format!("{} : partie quittee -> musique relancee", game.label()), LogLevel::Action);
        }
        let context = format!("{} : partie quittee -> musique relancee", game.label());
        let (started, logs) = self.try_resume_fallback(&context);
        if started || !logs.is_empty() {
            return logs;
        }
        if previous == Phase::InRound {
            self.last_action = format!("{} : partie quittee", game.label());
            vec![LogLine::info("Moteur", format!("{} : partie quittee, aucune musique n'etait en pause", game.label()))]
        } else {
            Vec::new()
        }
    }

    /// Tente de relancer une session deja en pause avant le round.
    /// Retourne (relance_effective, logs). Si rien n'a ete relance et que les
    /// logs sont vides, l'appelant applique son message "aucune musique".
    fn try_resume_fallback(&mut self, context: &str) -> (bool, Vec<LogLine>) {
        match self.media.resume_fallback() {
            Ok(result) if !result.labels.is_empty() => {
                let names = result.labels.join(", ");
                self.last_action = format!("Reprise : {names}");
                (true, vec![LogLine::action("Moteur", format!("{context} ({names})"))])
            }
            Ok(_) => (false, Vec::new()),
            Err(error) => {
                self.last_action = "Echec de la reprise".to_string();
                (false, vec![LogLine::warning("Moteur", format!("{context} : echec de la reprise : {error}"))])
            }
        }
    }

    fn resume_holding(&mut self, context: &str, level: LogLevel) -> Vec<LogLine> {
        match self.media.resume_paused() {
            Ok(result) if !result.labels.is_empty() => {
                let names = result.labels.join(", ");
                self.last_action = format!("Reprise : {names}");
                let text = format!("{context} ({names})");
                vec![match level {
                    LogLevel::Error => LogLine::error("Moteur", text),
                    LogLevel::Warning => LogLine::warning("Moteur", text),
                    _ => LogLine::action("Moteur", text),
                }]
            }
            Ok(result) => {
                self.last_action = "Aucune session a relancer".to_string();
                let text = match result.note {
                    Some(note) => format!("{context} : {note}"),
                    None => format!("{context} : aucune session retenue n'a pu etre relancee"),
                };
                vec![LogLine::warning("Moteur", text)]
            }
            Err(error) => {
                self.last_action = "Echec de la reprise".to_string();
                vec![LogLine::error("Moteur", format!("{context} : echec de la reprise : {error}"))]
            }
        }
    }

    pub fn set_master_enabled(&mut self, enabled: bool) -> Vec<LogLine> {
        if self.master_enabled == enabled {
            return Vec::new();
        }
        self.master_enabled = enabled;
        let mut logs = Vec::new();
        if !enabled {
            if self.media.is_holding() {
                logs.extend(self.resume_holding("Automatisation desactivee -> musique relancee", LogLevel::Action));
            }
            self.media.clear_fallback();
            if self.active_game.is_some() {
                self.active_game = None;
                self.phase = Phase::Idle;
            }
            logs.push(LogLine::info("Moteur", "Automatisation desactivee"));
        } else {
            logs.push(LogLine::info("Moteur", "Automatisation activee"));
        }
        logs
    }

    pub fn set_game_enabled(&mut self, game: GameId, enabled: bool) -> Vec<LogLine> {
        if game == GameId::Test {
            return Vec::new();
        }
        let was_enabled = match game {
            GameId::Valorant => self.valorant_enabled,
            GameId::Cs2 => self.cs2_enabled,
            GameId::Test => true,
        };
        let effective_before = self.master_enabled && was_enabled;
        let effective_after = self.master_enabled && enabled;
        self.set_game_flag(game, enabled);

        let mut logs = Vec::new();
        if effective_before != effective_after {
            logs.push(LogLine::info("Moteur", format!("{} {}", game.label(), if enabled { "active" } else { "desactive" })));
        }
        if !enabled && self.active_game == Some(game) {
            if self.media.is_holding() {
                logs.extend(self.resume_holding(
                    &format!("{} desactive -> musique relancee", game.label()),
                    LogLevel::Action,
                ));
            }
            self.media.clear_fallback();
            self.active_game = None;
            self.phase = Phase::Idle;
        }
        logs
    }

    pub fn force_resume(&mut self) -> Vec<LogLine> {
        if self.media.is_holding() {
            return self.resume_holding("Reprise forcee -> musique relancee", LogLevel::Action);
        }
        let (started, logs) = self.try_resume_fallback("Reprise forcee -> musique relancee");
        if started || !logs.is_empty() {
            return logs;
        }
        self.last_action = "Reprise forcee : rien en pause".to_string();
        vec![LogLine::info("Moteur", "Reprise forcee : aucune musique n'est en pause")]
    }

    /// Test depuis l'interface, meme si l'automatisation est desactivee.
    pub fn simulate_round_start(&mut self) -> Vec<LogLine> {
        let mut logs = Vec::new();
        if self.media.is_holding() {
            logs.push(LogLine::info("Test", "Nettoyage de l'ancien test en cours"));
            logs.extend(self.resume_holding("Test : ancienne pause liberee", LogLevel::Info));
        }
        // La prochaine mise en pause armera elle-meme la session de secours.
        self.media.clear_fallback();
        self.active_game = None;
        self.phase = Phase::Idle;
        logs.extend(self.handle_event(GameEvent::new(GameId::Test, GameEventKind::RoundStarted)));
        logs
    }

    pub fn simulate_death(&mut self) -> Vec<LogLine> {
        if !(self.active_game == Some(GameId::Test) && self.phase == Phase::InRound) {
            return vec![LogLine::info("Test", "Clique d'abord sur \"Demarrer un round (test)\"")];
        }
        self.handle_event(GameEvent::new(GameId::Test, GameEventKind::PlayerDied))
    }

    /// A appeler a la fermeture de l'application : on ne laisse jamais la
    /// musique bloquee en pause.
    pub fn shutdown(&mut self) -> Vec<LogLine> {
        if self.media.is_holding() {
            return self.resume_holding("Fermeture de l'application -> musique relancee", LogLevel::Action);
        }
        // A la fermeture, on ne demarre pas une musique que l'utilisateur
        // avait laissee en pause avant le round.
        self.media.clear_fallback();
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct MockMedia {
        playing: Vec<String>,
        paused: Vec<String>,
        /// Session deja en pause avant le round, que le controleur garde en
        /// secours pour la relancer a la mort.
        fallback: Vec<String>,
        pause_calls: usize,
        resume_calls: usize,
        fail_pause: bool,
        fail_resume: bool,
        fail_fallback: bool,
        other_music_playing: bool,
    }

    impl MockMedia {
        fn with_playing(labels: &[&str]) -> Self {
            Self { playing: labels.iter().map(|s| s.to_string()).collect(), ..Default::default() }
        }

        fn with_paused(labels: &[&str]) -> Self {
            Self { fallback: labels.iter().map(|s| s.to_string()).collect(), ..Default::default() }
        }
    }

    impl MediaController for MockMedia {
        fn pause_playing(&mut self) -> anyhow::Result<MediaResult> {
            self.pause_calls += 1;
            if self.fail_pause {
                anyhow::bail!("boom pause");
            }
            let labels = std::mem::take(&mut self.playing);
            self.paused.extend(labels.iter().cloned());
            Ok(MediaResult { labels, note: None })
        }

        fn resume_paused(&mut self) -> anyhow::Result<MediaResult> {
            self.resume_calls += 1;
            if self.fail_resume {
                anyhow::bail!("boom resume");
            }
            if self.other_music_playing {
                self.paused.clear();
                return Ok(MediaResult { labels: Vec::new(), note: Some("une autre musique joue deja".into()) });
            }
            let labels = std::mem::take(&mut self.paused);
            self.playing = labels.clone();
            Ok(MediaResult { labels, note: None })
        }

        fn is_holding(&self) -> bool {
            !self.paused.is_empty()
        }

        fn paused_labels(&self) -> Vec<String> {
            self.paused.clone()
        }

        fn resume_fallback(&mut self) -> anyhow::Result<MediaResult> {
            if self.fail_fallback {
                anyhow::bail!("boom fallback");
            }
            if self.fallback.is_empty() {
                return Ok(MediaResult::default());
            }
            if !self.playing.is_empty() {
                self.fallback.clear();
                return Ok(MediaResult { labels: Vec::new(), note: Some("une autre musique joue deja".into()) });
            }
            let labels = std::mem::take(&mut self.fallback);
            self.playing = labels.clone();
            Ok(MediaResult { labels, note: None })
        }

        fn clear_fallback(&mut self) {
            self.fallback.clear();
        }
    }

    fn engine_with(media: MockMedia) -> AutomationEngine {
        AutomationEngine::new(true, true, true, Box::new(media))
    }

    fn ev(game: GameId, kind: GameEventKind) -> GameEvent {
        GameEvent::new(game, kind)
    }

    #[test]
    fn round_start_pauses_and_death_resumes() {
        let mut engine = engine_with(MockMedia::with_playing(&["Spotify - Song"]));
        engine.handle_event(ev(GameId::Valorant, GameEventKind::RoundStarted));
        let snap = engine.snapshot();
        assert_eq!(snap.phase, Phase::InRound);
        assert_eq!(snap.active_game, Some(GameId::Valorant));
        assert!(snap.holding_media);
        assert_eq!(snap.paused_labels, vec!["Spotify - Song"]);

        engine.handle_event(ev(GameId::Valorant, GameEventKind::PlayerDied));
        let snap = engine.snapshot();
        assert_eq!(snap.phase, Phase::Dead);
        assert!(!snap.holding_media);
        assert!(snap.last_action.starts_with("Reprise"));
    }

    #[test]
    fn duplicate_events_do_not_double_pause_or_resume() {
        let mut engine = engine_with(MockMedia::with_playing(&["Chrome - Video"]));
        engine.handle_event(ev(GameId::Cs2, GameEventKind::RoundStarted));
        engine.handle_event(ev(GameId::Cs2, GameEventKind::RoundStarted));
        let snap = engine.snapshot();
        assert_eq!(snap.paused_labels, vec!["Chrome - Video"]);

        engine.handle_event(ev(GameId::Cs2, GameEventKind::PlayerDied));
        engine.handle_event(ev(GameId::Cs2, GameEventKind::PlayerDied));
        engine.handle_event(ev(GameId::Cs2, GameEventKind::RoundEnded));
        engine.handle_event(ev(GameId::Cs2, GameEventKind::GameInactive));
        let snap = engine.snapshot();
        assert_eq!(snap.phase, Phase::Idle);
        assert_eq!(snap.active_game, None);
        assert!(!snap.holding_media);
    }

    #[test]
    fn next_round_pauses_again_after_death() {
        let mut engine = engine_with(MockMedia::with_playing(&["Spotify"]));
        engine.handle_event(ev(GameId::Valorant, GameEventKind::RoundStarted));
        engine.handle_event(ev(GameId::Valorant, GameEventKind::PlayerDied));
        engine.handle_event(ev(GameId::Valorant, GameEventKind::RoundStarted));
        let snap = engine.snapshot();
        assert_eq!(snap.phase, Phase::InRound);
        assert_eq!(snap.paused_labels, vec!["Spotify"]);
    }

    #[test]
    fn no_music_playing_means_no_pause_and_no_resume() {
        let mut engine = engine_with(MockMedia::default());
        engine.handle_event(ev(GameId::Valorant, GameEventKind::RoundStarted));
        assert!(!engine.snapshot().holding_media);
        assert!(engine.snapshot().last_action.contains("aucune musique"));
        engine.handle_event(ev(GameId::Valorant, GameEventKind::PlayerDied));
        assert_eq!(engine.snapshot().phase, Phase::Dead);
        assert!(!engine.snapshot().holding_media);
    }

    #[test]
    fn surviving_a_round_resumes_music() {
        let mut engine = engine_with(MockMedia::with_playing(&["Spotify"]));
        engine.handle_event(ev(GameId::Valorant, GameEventKind::RoundStarted));
        engine.handle_event(ev(GameId::Valorant, GameEventKind::RoundEnded));
        let snap = engine.snapshot();
        assert_eq!(snap.phase, Phase::RoundEnded);
        assert!(!snap.holding_media);
        assert!(snap.last_action.starts_with("Reprise"));
    }

    #[test]
    fn leaving_game_while_paused_resumes_and_resets() {
        let mut engine = engine_with(MockMedia::with_playing(&["Spotify"]));
        engine.handle_event(ev(GameId::Cs2, GameEventKind::RoundStarted));
        engine.handle_event(ev(GameId::Cs2, GameEventKind::GameInactive));
        let snap = engine.snapshot();
        assert_eq!(snap.phase, Phase::Idle);
        assert_eq!(snap.active_game, None);
        assert!(!snap.holding_media);
    }

    #[test]
    fn inactive_event_for_other_game_is_ignored() {
        let mut engine = engine_with(MockMedia::with_playing(&["Spotify"]));
        engine.handle_event(ev(GameId::Cs2, GameEventKind::RoundStarted));
        engine.handle_event(ev(GameId::Valorant, GameEventKind::GameInactive));
        assert!(engine.snapshot().holding_media);
        assert_eq!(engine.snapshot().active_game, Some(GameId::Cs2));
    }

    #[test]
    fn other_game_round_start_is_ignored_while_one_is_active() {
        let mut engine = engine_with(MockMedia::with_playing(&["Spotify"]));
        engine.handle_event(ev(GameId::Cs2, GameEventKind::RoundStarted));
        engine.handle_event(ev(GameId::Valorant, GameEventKind::RoundStarted));
        let snap = engine.snapshot();
        assert_eq!(snap.active_game, Some(GameId::Cs2));
        assert_eq!(snap.paused_labels, vec!["Spotify"]);
        engine.handle_event(ev(GameId::Valorant, GameEventKind::PlayerDied));
        assert!(engine.snapshot().holding_media);
    }

    #[test]
    fn disabling_game_resumes_and_ignores_future_events() {
        let mut engine = engine_with(MockMedia::with_playing(&["Spotify"]));
        engine.handle_event(ev(GameId::Valorant, GameEventKind::RoundStarted));
        let logs = engine.set_game_enabled(GameId::Valorant, false);
        assert!(logs.iter().any(|l| l.level == LogLevel::Action));
        let snap = engine.snapshot();
        assert!(!snap.holding_media);
        assert!(!snap.valorant_enabled);
        assert_eq!(snap.active_game, None);

        engine.set_game_enabled(GameId::Valorant, true);
        engine.handle_event(ev(GameId::Valorant, GameEventKind::RoundStarted));
        assert!(engine.snapshot().holding_media);
    }

    #[test]
    fn cs2_events_are_ignored_when_valorant_only_is_disabled() {
        let mut engine = engine_with(MockMedia::with_playing(&["Spotify"]));
        engine.set_game_enabled(GameId::Cs2, false);
        engine.handle_event(ev(GameId::Cs2, GameEventKind::RoundStarted));
        assert!(!engine.snapshot().holding_media);
        engine.handle_event(ev(GameId::Valorant, GameEventKind::RoundStarted));
        assert!(engine.snapshot().holding_media);
    }

    #[test]
    fn disabling_master_resumes_and_ignores_all_games() {
        let mut engine = engine_with(MockMedia::with_playing(&["Spotify"]));
        engine.handle_event(ev(GameId::Cs2, GameEventKind::RoundStarted));
        engine.set_master_enabled(false);
        let snap = engine.snapshot();
        assert!(!snap.holding_media);
        assert_eq!(snap.phase, Phase::Idle);
        engine.handle_event(ev(GameId::Cs2, GameEventKind::RoundStarted));
        engine.handle_event(ev(GameId::Valorant, GameEventKind::RoundStarted));
        assert!(!engine.snapshot().holding_media);
        engine.set_master_enabled(true);
        engine.handle_event(ev(GameId::Cs2, GameEventKind::RoundStarted));
        assert!(engine.snapshot().holding_media);
    }

    #[test]
    fn force_resume_prevents_double_resume_on_death() {
        let mut engine = engine_with(MockMedia::with_playing(&["Spotify"]));
        engine.handle_event(ev(GameId::Valorant, GameEventKind::RoundStarted));
        engine.force_resume();
        let snap = engine.snapshot();
        assert!(!snap.holding_media);
        // ForceResume garde le round actif : la mort ne doit rien relancer.
        assert_eq!(snap.phase, Phase::InRound);
        engine.handle_event(ev(GameId::Valorant, GameEventKind::PlayerDied));
        let snap = engine.snapshot();
        assert_eq!(snap.phase, Phase::Dead);
        assert!(!snap.holding_media);
        assert!(snap.last_action.contains("musique deja libre"));
    }

    #[test]
    fn simulation_works_even_when_automation_is_disabled() {
        let mut engine = engine_with(MockMedia::with_playing(&["Spotify"]));
        engine.set_master_enabled(false);
        engine.simulate_round_start();
        let snap = engine.snapshot();
        assert_eq!(snap.active_game, Some(GameId::Test));
        assert!(snap.holding_media);
        engine.simulate_death();
        let snap = engine.snapshot();
        assert_eq!(snap.phase, Phase::Dead);
        assert!(!snap.holding_media);
    }

    #[test]
    fn simulation_cleans_previous_simulation() {
        let mut engine = engine_with(MockMedia::with_playing(&["Spotify"]));
        engine.simulate_round_start();
        engine.simulate_round_start();
        let snap = engine.snapshot();
        assert_eq!(snap.active_game, Some(GameId::Test));
        assert_eq!(snap.paused_labels, vec!["Spotify"]);
    }

    #[test]
    fn pause_failure_is_reported_and_not_marked_as_holding() {
        let mut media = MockMedia::with_playing(&["Spotify"]);
        media.fail_pause = true;
        let mut engine = engine_with(media);
        let logs = engine.handle_event(ev(GameId::Valorant, GameEventKind::RoundStarted));
        assert!(logs.iter().any(|l| l.level == LogLevel::Error));
        assert!(!engine.snapshot().holding_media);
        let logs = engine.handle_event(ev(GameId::Valorant, GameEventKind::PlayerDied));
        assert!(logs.iter().any(|l| l.text.contains("aucune musique")));
    }

    #[test]
    fn other_music_started_during_round_blocks_our_resume_with_a_note() {
        let mut media = MockMedia::with_playing(&["Spotify"]);
        media.other_music_playing = true;
        let mut engine = engine_with(media);
        engine.handle_event(ev(GameId::Valorant, GameEventKind::RoundStarted));
        let logs = engine.handle_event(ev(GameId::Valorant, GameEventKind::PlayerDied));
        assert!(logs.iter().any(|l| l.text.contains("une autre musique joue deja")));
        let snap = engine.snapshot();
        assert!(!snap.holding_media);
        assert_eq!(snap.phase, Phase::Dead);
    }

    #[test]
    fn death_resumes_music_that_was_already_paused_before_the_round() {
        // Cas reel : BitChord etait en pause avant le debut du round.
        let mut engine = engine_with(MockMedia::with_paused(&["BitChord - Tuesday (Slowed)"]));
        let logs = engine.handle_event(ev(GameId::Valorant, GameEventKind::RoundStarted));
        assert!(logs.iter().any(|l| l.text.contains("aucune musique en lecture")));
        let snap = engine.snapshot();
        assert_eq!(snap.phase, Phase::InRound);
        assert!(!snap.holding_media);

        let logs = engine.handle_event(ev(GameId::Valorant, GameEventKind::PlayerDied));
        assert!(logs.iter().any(|l| l.level == LogLevel::Action
            && l.text.contains("mort -> musique relancee (BitChord - Tuesday (Slowed))")));
        let snap = engine.snapshot();
        assert_eq!(snap.phase, Phase::Dead);
        assert_eq!(snap.last_action, "Reprise : BitChord - Tuesday (Slowed)");

        // Le round suivant repose la musique normalement, puis la relance a la mort.
        let logs = engine.handle_event(ev(GameId::Valorant, GameEventKind::RoundStarted));
        assert!(logs.iter().any(|l| l.text.contains("round lance -> musique en pause")));
        let snap = engine.snapshot();
        assert!(snap.holding_media);
        assert_eq!(snap.paused_labels, vec!["BitChord - Tuesday (Slowed)"]);
        engine.handle_event(ev(GameId::Valorant, GameEventKind::PlayerDied));
        assert!(!engine.snapshot().holding_media);
    }

    #[test]
    fn round_end_alive_resumes_music_paused_before_the_round() {
        let mut engine = engine_with(MockMedia::with_paused(&["BitChord"]));
        engine.handle_event(ev(GameId::Valorant, GameEventKind::RoundStarted));
        let logs = engine.handle_event(ev(GameId::Valorant, GameEventKind::RoundEnded));
        assert!(logs.iter().any(|l| l.level == LogLevel::Action
            && l.text.contains("fin du round (survivant) -> musique relancee (BitChord)")));
        assert_eq!(engine.snapshot().phase, Phase::RoundEnded);
    }

    #[test]
    fn leaving_game_resumes_music_paused_before_the_round() {
        let mut engine = engine_with(MockMedia::with_paused(&["BitChord"]));
        engine.handle_event(ev(GameId::Cs2, GameEventKind::RoundStarted));
        let logs = engine.handle_event(ev(GameId::Cs2, GameEventKind::GameInactive));
        assert!(logs.iter().any(|l| l.level == LogLevel::Action
            && l.text.contains("partie quittee -> musique relancee (BitChord)")));
        assert_eq!(engine.snapshot().phase, Phase::Idle);
    }

    #[test]
    fn force_resume_starts_music_paused_before_the_round() {
        let mut engine = engine_with(MockMedia::with_paused(&["BitChord"]));
        engine.handle_event(ev(GameId::Valorant, GameEventKind::RoundStarted));
        let logs = engine.force_resume();
        assert!(logs.iter().any(|l| l.level == LogLevel::Action
            && l.text.contains("Reprise forcee -> musique relancee (BitChord)")));
        assert_eq!(engine.snapshot().phase, Phase::InRound);
    }

    #[test]
    fn shutdown_does_not_start_music_that_was_paused_before_the_round() {
        let mut engine = engine_with(MockMedia::with_paused(&["BitChord"]));
        engine.handle_event(ev(GameId::Valorant, GameEventKind::RoundStarted));
        let logs = engine.shutdown();
        assert!(logs.is_empty());
        // La session de secours a ete oubliee : une reprise forcee ne demarre rien.
        let logs = engine.force_resume();
        assert!(logs.iter().any(|l| l.text.contains("aucune musique")));
    }

    #[test]
    fn fallback_error_is_reported_on_death() {
        let mut media = MockMedia::with_paused(&["BitChord"]);
        media.fail_fallback = true;
        let mut engine = engine_with(media);
        engine.handle_event(ev(GameId::Valorant, GameEventKind::RoundStarted));
        let logs = engine.handle_event(ev(GameId::Valorant, GameEventKind::PlayerDied));
        assert!(logs.iter().any(|l| l.level == LogLevel::Warning && l.text.contains("boom fallback")));
        assert_eq!(engine.snapshot().phase, Phase::Dead);
    }

    #[test]
    fn disabling_master_forgets_the_fallback_session() {
        let mut engine = engine_with(MockMedia::with_paused(&["BitChord"]));
        engine.handle_event(ev(GameId::Valorant, GameEventKind::RoundStarted));
        let logs = engine.set_master_enabled(false);
        assert!(!logs.iter().any(|l| l.text.contains("relancee")));
        engine.set_master_enabled(true);
        let logs = engine.force_resume();
        assert!(logs.iter().any(|l| l.text.contains("aucune musique")));
    }

    #[test]
    fn shutdown_resumes_if_holding() {
        let mut engine = engine_with(MockMedia::with_playing(&["Spotify"]));
        engine.handle_event(ev(GameId::Cs2, GameEventKind::RoundStarted));
        let logs = engine.shutdown();
        assert!(logs.iter().any(|l| l.level == LogLevel::Action));
        assert!(!engine.snapshot().holding_media);
    }
}
