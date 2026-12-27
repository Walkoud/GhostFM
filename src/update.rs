//! Mises a jour automatiques via GitHub Releases.
//!
//! - `check_for_update()` interroge la page GitHub `releases/latest` (simple
//!   redirection HTTP, sans API ni limite de requetes) et compare le tag avec
//!   la version compilee dans l'executable.
//! - `download_update()` telecharge l'asset `ghostfm.exe` de la release dans
//!   un dossier temporaire.
//! - `apply_update_and_restart()` lance ce nouvel executable avec
//!   `--apply-update <pid> <chemin>` : il attend la fermeture de l'ancien
//!   processus (qui a relance la musique), prend sa place et redemarre GhostFM.
//!   Meme mecanique pour la version portable et la version installee.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const REPO_URL: &str = "https://github.com/Walkoud/GhostFM";
const LATEST_RELEASE_URL: &str = "https://github.com/Walkoud/GhostFM/releases/latest";
const RELEASE_EXE_ASSET: &str = "ghostfm.exe";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub tag: String,
    pub version: String,
    pub exe_url: Option<String>,
    pub html_url: String,
}

/// Transforme un tag (`v0.2.0`) en version nue (`0.2.0`).
pub fn version_from_tag(tag: &str) -> String {
    tag.trim().trim_start_matches(['v', 'V']).to_string()
}

fn version_tuple(version: &str) -> (u64, u64, u64) {
    let normalized = version_from_tag(version);
    let mut parts = normalized
        .split(['.', '-', '+'])
        .map(|part| {
            part.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse::<u64>()
                .unwrap_or(0)
        });
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

/// Vrai si `candidate` est strictement plus recente que `current`.
pub fn is_newer(current: &str, candidate: &str) -> bool {
    version_tuple(candidate) > version_tuple(current)
}

fn http_client(timeout: Duration) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .user_agent(format!("GhostFM/{CURRENT_VERSION} (auto-update)"))
        .timeout(timeout)
        .build()
        .map_err(|error| error.to_string())
}

/// Extrait le tag de release d'une URL de redirection GitHub
/// (`https://github.com/Walkoud/GhostFM/releases/tag/v0.2.1`).
fn tag_from_location(location: &str) -> Option<String> {
    let marker = "/releases/tag/";
    let after = location.split(marker).nth(1)?;
    let tag = after.split(['?', '#', '/']).next().unwrap_or("").trim();
    if tag.is_empty() {
        None
    } else {
        Some(tag.to_string())
    }
}

/// URL de telechargement direct de l'executable pour un tag donne
/// (asset publie par le workflow Release).
fn release_exe_url(tag: &str) -> String {
    format!("{REPO_URL}/releases/download/{tag}/{RELEASE_EXE_ASSET}")
}

/// Verifie la derniere release GitHub via la redirection de `releases/latest`
/// (aucune API, aucune limite de requetes). `Ok(None)` : GhostFM est a jour.
pub fn check_for_update() -> Result<Option<UpdateInfo>, String> {
    let client = reqwest::blocking::Client::builder()
        .user_agent(format!("GhostFM/{CURRENT_VERSION} (auto-update)"))
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|error| error.to_string())?;
    let response = client
        .get(LATEST_RELEASE_URL)
        .send()
        .map_err(|error| error.to_string())?;
    let status = response.status();
    if status.as_u16() == 404 {
        return Ok(None);
    }
    if !status.is_redirection() {
        return Err(format!("unexpected GitHub response (HTTP {status})"));
    }
    let location = response
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| "GitHub redirect has no Location header".to_string())?;
    let tag = tag_from_location(location).ok_or_else(|| "can't read release tag".to_string())?;
    let version = version_from_tag(&tag);
    if !is_newer(CURRENT_VERSION, &version) {
        return Ok(None);
    }
    Ok(Some(UpdateInfo {
        exe_url: Some(release_exe_url(&tag)),
        html_url: format!("{REPO_URL}/releases/tag/{tag}"),
        tag,
        version,
    }))
}

/// Telecharge le nouvel executable dans un dossier temporaire et verifie que
/// c'est bien un binaire Windows non vide.
pub fn download_update(info: &UpdateInfo) -> Result<PathBuf, String> {
    let url = info
        .exe_url
        .as_deref()
        .ok_or_else(|| format!("release {} has no {} asset", info.tag, RELEASE_EXE_ASSET))?;
    let client = http_client(Duration::from_secs(180))?;
    let bytes = client
        .get(url)
        .send()
        .map_err(|error| error.to_string())?
        .error_for_status()
        .map_err(|error| error.to_string())?
        .bytes()
        .map_err(|error| error.to_string())?;
    if bytes.len() < 1_000_000 || !bytes.starts_with(b"MZ") {
        return Err("downloaded file is not a valid GhostFM executable".to_string());
    }
    let dir = std::env::temp_dir().join(format!("ghostfm-update-{}", info.version));
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    let tmp = dir.join("ghostfm.new.exe");
    let final_path = dir.join("ghostfm.exe");
    fs::write(&tmp, &bytes).map_err(|error| error.to_string())?;
    fs::rename(&tmp, &final_path).map_err(|error| error.to_string())?;
    Ok(final_path)
}

/// Lance le nouvel executable en mode `--apply-update` : il attend la fin du
/// processus courant, remplace l'ancien exe et redemarre GhostFM.
pub fn apply_update_and_restart(new_exe: &Path) -> Result<(), String> {
    let current = std::env::current_exe().map_err(|error| error.to_string())?;
    let mut command = Command::new(new_exe);
    command
        .arg("--apply-update")
        .arg(std::process::id().to_string())
        .arg(&current);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        command.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
    }
    command.spawn().map_err(|error| error.to_string())?;
    Ok(())
}

/// Mode `--apply-update <pid> <cible>` execute par le nouvel executable.
/// Retourne un code de sortie (0 = ok).
pub fn run_apply_update(pid: u32, target: &Path) -> i32 {
    let deadline = Instant::now() + Duration::from_secs(30);
    let old = target.with_extension("old.exe");
    // 1) Attendre que l'ancien processus soit ferme (son exe n'est plus verrouille).
    let mut renamed = false;
    while Instant::now() < deadline {
        let _ = fs::remove_file(&old);
        if fs::rename(target, &old).is_ok() {
            renamed = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    if !renamed {
        // Impossible de deplacer l'ancien exe : on retente un remplacement direct.
        let me = match std::env::current_exe() {
            Ok(path) => path,
            Err(_) => return 1,
        };
        let _ = fs::copy(&me, target);
        let _ = Command::new(target).spawn();
        return 1;
    }

    // 2) Copier le nouvel exe a la place de l'ancien (avec quelques essais).
    let me = match std::env::current_exe() {
        Ok(path) => path,
        Err(_) => return 1,
    };
    let mut copied = false;
    for _ in 0..25 {
        if fs::copy(&me, target).is_ok() {
            copied = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    if !copied {
        // Echec : on remet l'ancien exe en place et on le relance.
        let _ = fs::rename(&old, target);
        let _ = Command::new(target).spawn();
        return 1;
    }

    // 3) Redemarrer GhostFM dans sa nouvelle version. Petite pause pour laisser
    //    Windows liberer les sockets de l'ancien processus (port GSI CS2).
    std::thread::sleep(Duration::from_millis(900));
    let _ = Command::new(target).spawn();
    let _ = pid;
    // 4) L'ancien exe ne peut etre supprime qu'une fois le nouveau bien lance ;
    //    on retente quelques fois sans bloquer.
    for _ in 0..10 {
        if fs::remove_file(&old).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison_handles_tags_and_numbers() {
        assert_eq!(version_from_tag("v0.2.0"), "0.2.0");
        assert_eq!(version_from_tag("V1.2.3"), "1.2.3");
        assert!(is_newer("0.1.0", "0.2.0"));
        assert!(is_newer("0.1.0", "v0.1.1"));
        assert!(is_newer("0.2.0", "0.10.0"));
        assert!(is_newer("1.9.9", "2.0.0"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.1.9"));
        assert!(!is_newer("0.2.0", "v0.2.0"));
    }

    #[test]
    fn release_tag_and_asset_url_are_built_from_github_redirect() {
        assert_eq!(
            tag_from_location("https://github.com/Walkoud/GhostFM/releases/tag/v0.2.1"),
            Some("v0.2.1".to_string())
        );
        assert_eq!(
            tag_from_location("https://github.com/Walkoud/GhostFM/releases/tag/v0.10.0?foo=bar"),
            Some("v0.10.0".to_string())
        );
        assert_eq!(tag_from_location("https://github.com/Walkoud/GhostFM/releases"), None);
        assert_eq!(
            release_exe_url("v0.2.1"),
            "https://github.com/Walkoud/GhostFM/releases/download/v0.2.1/ghostfm.exe"
        );
    }

    #[test]
    fn current_version_is_a_semver_string() {
        let parts: Vec<&str> = CURRENT_VERSION.split('.').collect();
        assert_eq!(parts.len(), 3, "version attendue x.y.z : {CURRENT_VERSION}");
        assert!(parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit())));
    }
}
