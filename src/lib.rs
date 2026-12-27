//! GhostFM : coupe la musique Windows au debut des rounds Valorant / CS2 et
//! la relance a la mort du joueur.
//!
//! Architecture : adaptateurs de jeu -> moteur central -> controle des medias
//! Windows (GSMTC). Le binaire GUI (`src/main.rs`) et la CLI de diagnostic
//! (`src/bin/ghostfm-cli.rs`) partagent cette bibliotheque.

pub mod app;
pub mod core;
pub mod diagnostics;
pub mod games;
pub mod i18n;
pub mod media;
pub mod state;
pub mod update;
pub mod valorant_hud;

// Le code HUD vendorise (MIT, secondjb/valorant-hushed) importe `crate::config`,
// `crate::frame`, etc. On expose donc ses modules a la racine.
pub use valorant_hud::{capture, config, detectors, frame, lockfile, state_machine};
