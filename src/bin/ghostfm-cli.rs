//! Compagnon console de GhostFM : auto-test, test GSMTC reel, installation de
//! la config CS2, surveillance HUD. Partage exactement le meme code que le GUI.

use ghostfm::diagnostics;
use ghostfm::games::cs2::{install_cs2_config, CS2_GSI_PORT};
use ghostfm::state::APP_NAME;

fn print_help() {
    println!("{APP_NAME} {} - command line tools", ghostfm::update::CURRENT_VERSION);
    println!("  ghostfm-cli.exe --version      prints the installed version");
    println!("  ghostfm-cli.exe --self-test    checks HUD templates, DXGI capture, CS2 GSI server -> engine");
    println!("  ghostfm-cli.exe --gsmtc-test   really pauses/resumes a Windows media session (restores its state)");
    println!("  ghostfm-cli.exe --install-cs2  installs the CS2 Game State Integration config");
    println!("  ghostfm-cli.exe --hud-watch [seconds]  watches the Valorant HUD (read-only) and saves frames on state changes");
    println!("  ghostfm-cli.exe --help");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        print_help();
        return;
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_help();
        return;
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("{APP_NAME} {}", ghostfm::update::CURRENT_VERSION);
        return;
    }
    if args.iter().any(|a| a == "--self-test") {
        std::process::exit(if diagnostics::run_self_test() { 0 } else { 1 });
    }
    if args.iter().any(|a| a == "--gsmtc-test") {
        std::process::exit(if diagnostics::run_gsmtc_test() { 0 } else { 1 });
    }
    if let Some(index) = args.iter().position(|a| a == "--hud-watch") {
        let seconds: u64 = args
            .get(index + 1)
            .and_then(|s| s.parse().ok())
            .unwrap_or(180);
        std::process::exit(if diagnostics::run_hud_watch(seconds) { 0 } else { 1 });
    }
    if args.iter().any(|a| a == "--install-cs2") {
        match install_cs2_config(CS2_GSI_PORT) {
            Ok(path) => {
                println!("CS2 GSI config installed: {}", path.display());
                println!("Restart CS2 if it was already running.");
                std::process::exit(0);
            }
            Err(error) => {
                eprintln!("Failed to install CS2 config: {error}");
                std::process::exit(1);
            }
        }
    }
    eprintln!("Unknown option. Use --help.");
    std::process::exit(2);
}
