//! Controle des medias Windows via GSMTC (Global System Media Transport
//! Controls). C'est l'API officielle utilisee par les touches multimedia du
//! clavier : elle marche avec Spotify, les navigateurs, Apple Music, etc.

use std::collections::HashSet;

use anyhow::{anyhow, Context};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession,
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};

use crate::core::engine::{MediaController, MediaResult};

struct PausedSession {
    session: GlobalSystemMediaTransportControlsSession,
    app_id: String,
    label: String,
}

#[derive(Default)]
pub struct WindowsMediaController {
    /// Sessions que l'outil a lui-meme mises en pause pendant le round.
    paused: Vec<PausedSession>,
    /// Sessions musique qui etaient deja en pause avant le round : relancees
    /// a la mort / fin de round si l'outil n'a rien eu a mettre en pause.
    fallback: Vec<PausedSession>,
}

struct LiveSession {
    session: GlobalSystemMediaTransportControlsSession,
    app_id: String,
    title: String,
}

fn enumerate_sessions() -> anyhow::Result<Vec<LiveSession>> {
    let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .context("GSMTC indisponible")?
        .get()
        .context("GSMTC: impossible d'obtenir le gestionnaire de sessions")?;
    let sessions = manager.GetSessions().context("GSMTC: liste des sessions indisponible")?;
    let count = sessions.Size().unwrap_or(0);
    let mut out = Vec::with_capacity(count as usize);
    for index in 0..count {
        let Ok(session) = sessions.GetAt(index) else {
            continue;
        };
        let Ok(app_id) = session.SourceAppUserModelId() else {
            continue;
        };
        let title = session
            .TryGetMediaPropertiesAsync()
            .ok()
            .and_then(|op| op.get().ok())
            .and_then(|props| props.Title().ok())
            .map(|s| s.to_string_lossy())
            .unwrap_or_default();
        out.push(LiveSession {
            session,
            app_id: app_id.to_string_lossy(),
            title: title.trim().to_string(),
        });
    }
    Ok(out)
}

fn playback_status(session: &GlobalSystemMediaTransportControlsSession) -> Option<PlaybackStatus> {
    session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()
}

fn is_playing(session: &GlobalSystemMediaTransportControlsSession) -> bool {
    playback_status(session) == Some(PlaybackStatus::Playing)
}

pub fn friendly_app_name(app_id: &str) -> String {
    let lower = app_id.to_ascii_lowercase();
    let known = [
        ("bitchord", "BitChord"),
        ("spotify", "Spotify"),
        ("chrome", "Chrome"),
        ("msedge", "Edge"),
        ("firefox", "Firefox"),
        ("brave", "Brave"),
        ("opera", "Opera"),
        ("vivaldi", "Vivaldi"),
        ("zunemusic", "Lecteur multimedia Windows"),
        ("media player", "Lecteur multimedia Windows"),
        ("wmplayer", "Windows Media Player"),
        ("musicbee", "MusicBee"),
        ("foobar", "foobar2000"),
        ("applemusic", "Apple Music"),
        ("itunes", "iTunes"),
        ("deezer", "Deezer"),
        ("tidal", "Tidal"),
        ("prism", "Prism"),
        ("vlc", "VLC"),
    ];
    for (needle, name) in known {
        if lower.contains(needle) {
            return name.to_string();
        }
    }
    let trimmed = app_id.trim();
    let trimmed = trimmed.strip_suffix(".exe").unwrap_or(trimmed);
    if trimmed.is_empty() {
        "Lecteur inconnu".to_string()
    } else {
        trimmed.to_string()
    }
}

fn short_title(title: &str) -> String {
    let mut chars = title.chars();
    let shortened: String = chars.by_ref().take(52).collect();
    if chars.next().is_some() {
        format!("{shortened}...")
    } else {
        shortened
    }
}

fn session_label(app_id: &str, title: &str) -> String {
    let app = friendly_app_name(app_id);
    if title.is_empty() {
        app
    } else {
        format!("{app} - {}", short_title(title))
    }
}

/// Priorite d'une session en pause pour la reprise de secours : les applis
/// musique passent avant les navigateurs, et une session avec un titre avant
/// une session sans titre.
fn fallback_priority(app_id: &str, has_title: bool) -> u8 {
    let lower = app_id.to_ascii_lowercase();
    let music_apps = [
        "bitchord", "spotify", "zunemusic", "musicbee", "applemusic", "itunes", "deezer", "tidal",
        "prism", "foobar", "aimp", "vlc", "wmplayer", "music",
    ];
    let browsers = ["chrome", "msedge", "firefox", "brave", "opera", "vivaldi"];
    let base = if music_apps.iter().any(|needle| lower.contains(needle)) {
        0
    } else if browsers.iter().any(|needle| lower.contains(needle)) {
        1
    } else {
        2
    };
    if has_title {
        base
    } else {
        base + 4
    }
}

impl WindowsMediaController {
    pub fn new() -> Self {
        Self::default()
    }
}

impl MediaController for WindowsMediaController {
    fn pause_playing(&mut self) -> anyhow::Result<MediaResult> {
        let live = enumerate_sessions()?;
        self.fallback.clear();
        let mut playing = Vec::new();
        let mut paused_candidates: Vec<(u8, PausedSession)> = Vec::new();

        for item in live {
            match playback_status(&item.session) {
                Some(PlaybackStatus::Playing) => playing.push(item),
                Some(PlaybackStatus::Paused) => {
                    let label = session_label(&item.app_id, &item.title);
                    let priority = fallback_priority(&item.app_id, !item.title.is_empty());
                    paused_candidates.push((
                        priority,
                        PausedSession { session: item.session, app_id: item.app_id, label },
                    ));
                }
                _ => {}
            }
        }

        let playing_seen = !playing.is_empty();
        let mut result = MediaResult::default();
        let mut first_error: Option<anyhow::Error> = None;
        let mut refused = 0usize;

        for item in playing {
            let label = session_label(&item.app_id, &item.title);
            match item.session.TryPauseAsync().and_then(|op| op.get()) {
                Ok(true) => {
                    result.labels.push(label.clone());
                    self.paused.push(PausedSession {
                        session: item.session,
                        app_id: item.app_id,
                        label,
                    });
                }
                Ok(false) => refused += 1,
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error.into());
                    }
                }
            }
        }

        if result.labels.is_empty() {
            if let Some(error) = first_error {
                return Err(error).context("le lecteur a refuse la pause");
            }
            if refused > 0 {
                result.note = Some("le lecteur a refuse la pause".to_string());
            }
            // Aucune musique ne jouait au debut du round : on garde en
            // secours la session deja en pause (BitChord, Spotify...) pour la
            // relancer a la mort.
            if !playing_seen && !paused_candidates.is_empty() {
                paused_candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.label.cmp(&b.1.label)));
                self.fallback = paused_candidates.into_iter().map(|(_, item)| item).collect();
                if result.note.is_none() {
                    result.note = Some("reprise a la mort de la session deja en pause".to_string());
                }
            }
        }
        Ok(result)
    }

    fn resume_paused(&mut self) -> anyhow::Result<MediaResult> {
        let paused = std::mem::take(&mut self.paused);
        if paused.is_empty() {
            return Ok(MediaResult::default());
        }

        // Si une autre application joue deja de la musique (lancee par
        // l'utilisateur pendant le round), on ne rajoute pas nos sessions
        // par-dessus : on oublie simplement ce que l'on avait mis en pause.
        let live = enumerate_sessions()?;
        let our_apps: HashSet<&str> = paused.iter().map(|p| p.app_id.as_str()).collect();
        let mut other_playing: Vec<String> = live
            .iter()
            .filter(|item| is_playing(&item.session) && !our_apps.contains(item.app_id.as_str()))
            .map(|item| friendly_app_name(&item.app_id))
            .collect();
        if !other_playing.is_empty() {
            other_playing.sort();
            other_playing.dedup();
            return Ok(MediaResult {
                labels: Vec::new(),
                note: Some(format!("une autre musique joue deja ({})", other_playing.join(", "))),
            });
        }

        let mut result = MediaResult::default();
        let mut refused = 0usize;
        let mut first_error: Option<anyhow::Error> = None;

        for item in paused {
            // L'utilisateur a peut-etre relance lui-meme cette session.
            if is_playing(&item.session) {
                continue;
            }
            match item.session.TryPlayAsync().and_then(|op| op.get()) {
                Ok(true) => result.labels.push(item.label),
                Ok(false) => refused += 1,
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(anyhow!(error));
                    }
                }
            }
        }

        if result.labels.is_empty() {
            if let Some(error) = first_error {
                result.note = Some(format!("le lecteur a refuse la reprise ({error})"));
            } else if refused > 0 {
                result.note = Some("le lecteur a refuse la reprise".to_string());
            }
        }
        Ok(result)
    }

    fn is_holding(&self) -> bool {
        !self.paused.is_empty()
    }

    fn paused_labels(&self) -> Vec<String> {
        self.paused.iter().map(|p| p.label.clone()).collect()
    }

    fn resume_fallback(&mut self) -> anyhow::Result<MediaResult> {
        let fallback = std::mem::take(&mut self.fallback);
        if fallback.is_empty() {
            return Ok(MediaResult::default());
        }

        // Une autre musique joue deja : on ne lance rien par-dessus.
        let live = enumerate_sessions()?;
        let mut other_playing: Vec<String> = live
            .iter()
            .filter(|item| is_playing(&item.session))
            .map(|item| friendly_app_name(&item.app_id))
            .collect();
        if !other_playing.is_empty() {
            other_playing.sort();
            other_playing.dedup();
            return Ok(MediaResult {
                labels: Vec::new(),
                note: Some(format!("une autre musique joue deja ({})", other_playing.join(", "))),
            });
        }

        // Une seule session : la plus prioritaire (appli musique avec titre).
        for item in fallback {
            if is_playing(&item.session) {
                continue;
            }
            // Verifie que l'appli tourne encore et que la session est toujours connue.
            let still_listed = live
                .iter()
                .any(|live_item| live_item.session.SourceAppUserModelId().map(|id| id.to_string_lossy()).unwrap_or_default() == item.app_id);
            if !still_listed {
                continue;
            }
            match item.session.TryPlayAsync().and_then(|op| op.get()) {
                Ok(true) => {
                    return Ok(MediaResult { labels: vec![item.label], note: None });
                }
                Ok(false) => continue,
                Err(_) => continue,
            }
        }
        Ok(MediaResult::default())
    }

    fn clear_fallback(&mut self) {
        self.fallback.clear();
    }
}

/// Diagnostic : liste les sessions GSMTC actuellement visibles.
pub fn debug_live_sessions() -> Vec<String> {
    match enumerate_sessions() {
        Ok(list) => list
            .into_iter()
            .map(|item| {
                let status = playback_status(&item.session)
                    .map(|s| format!("{s:?}"))
                    .unwrap_or_else(|| "?".to_string());
                format!("{} [{}] {}", friendly_app_name(&item.app_id), status, item.title)
            })
            .collect(),
        Err(error) => vec![format!("Erreur GSMTC: {error}")],
    }
}

/// Test fonctionnel GSMTC sur une vraie session Windows : relance une session
/// (de preference une session deja en pause), la met en pause via le meme
/// chemin que l'application, la relance, puis restaure son etat initial.
pub fn gsmtc_roundtrip_selftest() -> Result<Vec<String>, String> {
    use std::thread;
    use std::time::Duration;
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;

    let mut log = Vec::new();
    let live = enumerate_sessions().map_err(|e| format!("GSMTC : {e}"))?;
    if live.is_empty() {
        return Err("Aucune session GSMTC visible (lance une musique dans Spotify, Chrome, etc.).".into());
    }
    let target = live
        .iter()
        .find(|item| playback_status(&item.session) == Some(Status::Paused))
        .or_else(|| live.iter().find(|item| is_playing(&item.session)))
        .ok_or_else(|| "Aucune session GSMTC en lecture ou en pause a tester.".to_string())?;
    let label = session_label(&target.app_id, &target.title);
    let initial = playback_status(&target.session);
    log.push(format!("Session cible : {label} (statut initial : {initial:?})"));

    if initial == Some(Status::Paused) {
        let started = target
            .session
            .TryPlayAsync()
            .and_then(|op| op.get())
            .map_err(|e| format!("TryPlayAsync : {e}"))?;
        log.push(format!("Relance de test : {started}"));
        thread::sleep(Duration::from_millis(800));
    } else if initial != Some(Status::Playing) {
        return Err(format!("La session cible n'est ni en lecture ni en pause : {initial:?}"));
    }

    if !is_playing(&target.session) {
        return Err("La session n'est pas en lecture apres la relance de test.".into());
    }
    log.push("Session en lecture : OK".into());

    let mut controller = WindowsMediaController::new();
    let paused = controller.pause_playing().map_err(|e| format!("pause_playing : {e}"))?;
    if paused.labels.is_empty() {
        return Err("pause_playing n'a trouve aucune session en lecture.".into());
    }
    log.push(format!("Pause via le controleur : {}", paused.labels.join(", ")));
    thread::sleep(Duration::from_millis(800));
    if is_playing(&target.session) {
        return Err("La session joue encore apres pause_playing.".into());
    }
    log.push("Session bien mise en pause : OK".into());

    let resumed = controller.resume_paused().map_err(|e| format!("resume_paused : {e}"))?;
    if resumed.labels.is_empty() {
        return Err(format!(
            "resume_paused n'a relance aucune session (note : {:?}).",
            resumed.note
        ));
    }
    log.push(format!("Reprise via le controleur : {}", resumed.labels.join(", ")));
    thread::sleep(Duration::from_millis(800));
    if !is_playing(&target.session) {
        return Err("La session ne joue pas apres resume_paused.".into());
    }
    log.push("Session bien relancee : OK".into());

    if initial == Some(Status::Paused) {
        let _ = target.session.TryPauseAsync().and_then(|op| op.get());
        thread::sleep(Duration::from_millis(300));
        log.push("Etat initial restaure (session remise en pause).".into());
    }
    Ok(log)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn friendly_names_are_readable() {
        assert_eq!(friendly_app_name("Spotify.exe"), "Spotify");
        assert_eq!(friendly_app_name("Chrome"), "Chrome");
        assert_eq!(
            friendly_app_name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"),
            "Spotify"
        );
        assert_eq!(friendly_app_name("UnknownPlayer.exe"), "UnknownPlayer");
    }

    #[test]
    fn labels_and_titles_are_shortened() {
        let long = "a".repeat(80);
        let label = session_label("Spotify.exe", &long);
        assert!(label.starts_with("Spotify - "));
        assert!(label.ends_with("..."));
        assert!(label.chars().count() < 70);
        assert_eq!(session_label("Spotify.exe", ""), "Spotify");
    }
}
