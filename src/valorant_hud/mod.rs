//! Code de detection HUD Valorant vendorise depuis `secondjb/valorant-hushed`
//! (licence MIT, voir LICENSE-HUSHED-MIT.txt et THIRD_PARTY_NOTICES.md).
//! Seuls les modules necessaires sont conserves ; ils sont exposes a la racine
//! du crate via `pub use` dans `main.rs`.

pub mod capture;
pub mod config;
pub mod detectors;
pub mod frame;
pub mod lockfile;
pub mod state_machine;
