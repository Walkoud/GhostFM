// GhostFM : binaire principal (interface graphique).
// Le mode console (auto-test, installation CS2) est dans ghostfm-cli.exe.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::error::Error;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;

use ghostfm::app::{app_icon, GhostFmApp};
use ghostfm::core::worker::{spawn_engine_worker, EngineCommand};
use ghostfm::diagnostics;
use ghostfm::games::cs2::{install_cs2_config, spawn_cs2_adapter, CS2_GSI_PORT};
use ghostfm::games::valorant::spawn_valorant_adapter;
use ghostfm::state::{Settings, SharedState, APP_NAME};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();
    // Mode auto-update : execute par le nouvel executable telecharge. Il attend
    // la fin de l'ancien GhostFM, prend sa place puis redemarre l'application.
    if let Some(pos) = args.iter().position(|a| a == "--apply-update") {
        let pid = args
            .get(pos + 1)
            .and_then(|value| value.parse::<u32>().ok())
            .unwrap_or(0);
        let target = args.get(pos + 2).map(std::path::PathBuf::from);
        let code = match target {
            Some(target) => ghostfm::update::run_apply_update(pid, &target),
            None => 2,
        };
        std::process::exit(code);
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("{} {}", APP_NAME, ghostfm::update::CURRENT_VERSION);
        return Ok(());
    }
    if args.iter().any(|a| a == "--self-test") {
        std::process::exit(if diagnostics::run_self_test() { 0 } else { 1 });
    }
    if args.iter().any(|a| a == "--gsmtc-test") {
        std::process::exit(if diagnostics::run_gsmtc_test() { 0 } else { 1 });
    }
    if args.iter().any(|a| a == "--install-cs2") {
        match install_cs2_config(CS2_GSI_PORT) {
            Ok(path) => {
                println!("CS2 GSI config installed: {}", path.display());
                std::process::exit(0);
            }
            Err(error) => {
                eprintln!("Failed to install CS2 config: {error}");
                std::process::exit(1);
            }
        }
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{APP_NAME} {}", ghostfm::update::CURRENT_VERSION);
        println!("  ghostfm.exe       lance l'interface graphique");
        println!("  ghostfm.exe --version   affiche la version");
        println!("  En console, utilise ghostfm-cli.exe (--self-test, --gsmtc-test, --install-cs2).");
        return Ok(());
    }

    run_gui()
}

fn run_gui() -> Result<(), Box<dyn Error>> {
    let settings = Settings::load();
    ghostfm::i18n::set_lang(settings.language);
    let shared = Arc::new(SharedState::new(&settings, CS2_GSI_PORT));
    let (tx, rx) = mpsc::channel::<EngineCommand>();
    let stop = Arc::new(AtomicBool::new(false));

    let val_enabled = Arc::new(AtomicBool::new(settings.master_enabled && settings.valorant_enabled));
    let cs2_enabled = Arc::new(AtomicBool::new(settings.master_enabled && settings.cs2_enabled));

    let worker = spawn_engine_worker(rx, Arc::clone(&shared), settings.clone());
    let valorant_handle = spawn_valorant_adapter(
        tx.clone(),
        Arc::clone(&shared),
        Arc::clone(&val_enabled),
        Arc::clone(&stop),
    );
    let cs2_handle = spawn_cs2_adapter(
        CS2_GSI_PORT,
        tx.clone(),
        Arc::clone(&shared),
        Arc::clone(&cs2_enabled),
        Arc::clone(&stop),
    );

    let ui_shared = Arc::clone(&shared);
    let ui_tx = tx.clone();
    let ui_val = Arc::clone(&val_enabled);
    let ui_cs2 = Arc::clone(&cs2_enabled);
    let auto_update_check = settings.auto_update_check;

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            // Barre de titre maison (logo + boutons neon) : pas de barre Windows.
            .with_decorations(false)
            .with_inner_size([940.0, 568.0])
            .with_min_inner_size([780.0, 520.0])
            .with_icon(Arc::new(app_icon())),
        centered: true,
        ..Default::default()
    };

    let run_result = eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| {
            Ok(Box::new(GhostFmApp::new(
                cc,
                ui_shared,
                ui_tx,
                ui_val,
                ui_cs2,
                CS2_GSI_PORT,
                auto_update_check,
            )))
        }),
    );

    // Fermeture : on rend la main au moteur pour qu'il relance la musique
    // eventuellement en pause, puis on arrete proprement les adaptateurs.
    let _ = tx.send(EngineCommand::Shutdown);
    stop.store(true, Ordering::Relaxed);
    let _ = worker.join();
    let _ = cs2_handle.join();
    let _ = valorant_handle.join();

    run_result?;
    Ok(())
}
