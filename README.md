<p align="center">
  <img src="assets/logo.png" width="230" alt="GhostFM logo">
</p>

<h1 align="center">GhostFM</h1>

<p align="center">
  <em>Silence during the round. Tunes back when you're dead.<br>It doesn't judge your aim.</em>
</p>

<p align="center">
  <img alt="Platform" src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0ea5e9?style=for-the-badge">
  <img alt="Written in Rust" src="https://img.shields.io/badge/written%20in-Rust-f74c00?style=for-the-badge&logo=rust&logoColor=white">
  <img alt="License" src="https://img.shields.io/badge/license-MIT-a855f7?style=for-the-badge">
  <img alt="Release" src="https://img.shields.io/github/v/release/Walkoud/GhostFM?style=for-the-badge&color=22d3ee">
  <img alt="CI" src="https://img.shields.io/github/actions/workflow/status/Walkoud/GhostFM/ci.yml?style=for-the-badge&label=CI">
</p>

GhostFM is a small, open-source Windows desktop app **coded in Rust**. It **pauses your music** (Spotify, YouTube in Chrome, Edge, Firefox, Apple Music, BitChord, etc.) when a round starts in **Valorant** or **Counter-Strike 2**, and **resumes the exact same session when you die**.

No game log reading, no injection, no memory access, no account required.

![GhostFM main screen](docs/screenshot.png)

---

## Why GhostFM

- **Written in Rust** — one small native executable, no Electron, no runtime to install.
- **Installer, portable build and auto-update** — install it like a normal Windows app or just extract the zip. GhostFM checks GitHub Releases at startup and can update itself in one click (portable and installed versions both), then restarts.
- **Zero overhead at rest** — the window only redraws when something changes. Measured **0% GPU and 0% CPU when idle**.
- **Local only** — listens on `127.0.0.1`, never talks to an external server, never touches the game process.
- **7 languages** — English (default), French, German, Spanish, Turkish, Simplified Chinese and Russian, including the live log.

## What it does

| Situation | Music |
| --- | --- |
| Valorant: buy phase | Keeps playing |
| Valorant: 3 s left in buy phase | **Paused** (just before the round starts) |
| Valorant: round live, you are alive | Stays paused |
| Valorant: you die (or round ends / back to menu / game closes) | **Resumed** |
| Valorant: Deathmatch, Team Deathmatch, menu, agent select | Untouched |
| CS2: freeze time, warmup, menu | Keeps playing |
| CS2: phase switches to `live` | **Paused** |
| CS2: you die (health 0, or spectating another player) | **Resumed** |
| CS2: round ends while alive, back to menu, or no GSI data for 15 s | **Resumed** |

Important rules:

- If music is playing when the round starts, it is paused and **exactly that session** is resumed on death.
- If **nothing is playing** when the round starts but a music session is already paused (BitChord, Spotify, etc.), GhostFM keeps it as a fallback and **resumes it on death** (one session only, music apps before browsers).
- If you start **other** music during the round, GhostFM will not resume its own session on top of it.
- If there is **no music session at all** (neither playing nor paused), nothing is resumed on death.
- Turning automation off, disabling the game, or **closing the window** resumes any music GhostFM is holding paused.
- The **"Resume all"** button is a manual safety net.
- The **"Start a round (test)" / "Death (test)"** buttons test the whole flow with real music, without launching a game.

---

## Interface

![GhostFM advanced options](docs/screenshot-advanced.png)

- **Main screen**: big live status (waiting / round in progress / music paused / dead), **Automation** switch, separate **Valorant** and **Counter-Strike 2** cards, **GitHub** button, language selector.
- **Custom title bar**: GhostFM logo, neon minimize / maximize / close buttons, draggable and resizable window, double-click to maximize.
- **Advanced options**: technical notes, test buttons (start a round, death, resume all), CS2 config install / copy, **Updates** card (installed version, check / update now, automatic check toggle), recent log, link to the repository.
- **Auto-update**: when a newer GitHub release exists, the main screen shows an **Update available: vX.Y.Z** button. One click downloads the new `ghostfm.exe`, waits for the music to be resumed, replaces the executable and restarts GhostFM — works for both the installer and the portable version.
- **Languages**: English by default; French, German, Spanish, Turkish, Simplified Chinese and Russian from the selector. Your choice is saved in `settings.json` and applies to the whole UI, the Valorant / CS2 cards (updated instantly) and the **log** (UI + `app.log`).
- **Log**: recent events, also written to `%APPDATA%\GhostFM\app.log`. Settings live in `%APPDATA%\GhostFM\settings.json`. On first launch, GhostFM picks up the settings from the old `AutoMediaPause` folder if it exists.

Repository: [github.com/Walkoud/GhostFM](https://github.com/Walkoud/GhostFM).

---

## Download & quick start

Grab the latest files from the [Releases page](https://github.com/Walkoud/GhostFM/releases):

| File | What it is |
| --- | --- |
| `GhostFM-vX.Y.Z-windows-x64-setup.exe` | **Windows installer** (recommended): Start Menu shortcut, uninstaller, per-user install in `%LOCALAPPDATA%\Programs\GhostFM`, no admin rights needed. |
| `GhostFM-vX.Y.Z-windows-x64-portable.zip` | **Portable version**: extract anywhere and run `ghostfm.exe`, nothing is written outside `%APPDATA%\GhostFM`. |
| `ghostfm.exe` / `ghostfm-cli.exe` | Raw executables, used by auto-update (and for manual replacement). |
| `SHA256SUMS.txt` | SHA-256 checksums of every release file (used by Rustyard and other package managers to verify downloads). |

1. Run the installer (or extract the portable zip and run `ghostfm.exe`).
2. Play some music in Spotify, a browser, etc.
3. Launch Valorant or CS2. That's it.

### Auto-update

GhostFM checks the latest GitHub release at startup (can be turned off in **Advanced options → Updates**). When a new version is out:

- the main screen shows an **Update available: vX.Y.Z** button (and the Updates card in Advanced options shows the details);
- clicking it downloads the new `ghostfm.exe` from the release, closes GhostFM cleanly (paused music is resumed), swaps the executable and restarts the new version automatically — no reinstall needed, portable or installed.

### CS2: install the Game State Integration config

CS2 has to send its state to GhostFM on `http://127.0.0.1:32123/`.

- In the app: **"Install CS2 config"** (finds CS2 in your Steam libraries and writes `gamestate_integration_ghostfm.cfg` into `...\Counter-Strike Global Offensive\game\csgo\cfg\`, removing the old `gamestate_integration_automediapause.cfg` if present).
- From the command line: `ghostfm-cli.exe --install-cs2`.
- **Restart CS2** if it was already running so it loads the config.
- **"Copy config"** copies the text if you prefer to install it by hand.

### Valorant

Nothing to configure. GhostFM:

- reads the local Riot Client presence (local lockfile) to know when an allowed match is in progress (Competitive, Unrated, Swiftplay, Premier, Spike Rush, Custom);
- captures the screen read-only (DXGI Desktop Duplication, 4 frames/s) and analyses the HUD (timer, buy phase banner, round end banner, alive/dead HUD, scoreboard);
- only runs during an allowed match, and pauses HUD detection when the Valorant window is not in the foreground (the automatic end-of-buy-phase pause stays scheduled).

Reference setup: Valorant in 16:9, fullscreen or borderless window, HDR and SDR supported.

---

## Architecture

```
                 +------------------------------+
                 |        egui / eframe UI      |
                 |  (status, buttons, log)      |
                 +--------------+---------------+
                                | commands
                                v
+----------------+   GameEvent   +------------------------------+   pause/resume   +---------------------------+
| Valorant       +-------------->|       AutomationEngine       +----------------->|  WindowsMediaController   |
| adapter (HUD)  |               |  (state machine, rules)      |                  |  (Windows GSMTC, keeps    |
+----------------+               +------------------------------+                  |   exact sessions)         |
+----------------+   GameEvent            ^                                         +---------------------------+
| CS2 adapter    |------------------------+
| (GSI server)   |
+----------------+
```

Everything is written in Rust, split into a library and two binaries:

- `src/core/engine.rs`: **business core**, no dependency on Windows or any game. Types `GameId`, `GameEvent`, `MediaController`, state machine and unit tests. The only place that decides "pause" or "resume".
- `src/core/worker.rs`: thread owning the engine and the GSMTC controller; receives UI commands and adapter events, and wakes the UI only when something changes.
- `src/media/windows.rs`: `MediaController` implementation on top of GSMTC. Keeps the Windows media session objects it paused so it resumes exactly the same ones.
- `src/games/cs2.rs`: local HTTP GSI server (`tiny_http`), payload parser (`serde`), detector, config install, CS2 folder detection.
- `src/games/valorant.rs`: Valorant adapter wrapping the vendored HUD state machine and translating it into `GameEvent`.
- `src/valorant_hud/`: vendored HUD detection code (MIT) from `secondjb/valorant-hushed` (DXGI capture, image analysis, Riot lockfile gate, HUD state machine).
- `src/state.rs`: shared state between UI and threads, settings, log, on-demand UI wake-up.
- `src/i18n.rs`: translations for the UI, adapter texts and log lines (7 languages).
- `src/update.rs`: GitHub Releases update check, download and self-replacement (`--apply-update` mode).
- `src/app.rs`: eframe / egui interface (neon theme inspired by the logo, custom title bar, on-demand rendering, update button / card).
- `packaging/ghostfm.iss`: Inno Setup script used by the Release workflow to build the Windows installer.
- `src/main.rs` → `ghostfm.exe` (GUI) and `src/bin/ghostfm-cli.rs` → `ghostfm-cli.exe` (console tools).

### Adding another game

1. Write an adapter that emits `GameEvent`s (`RoundStarted`, `PlayerDied`, `RoundEnded`, `GameInactive`) and sends them with `EngineCommand::GameEvent`.
2. Add a `GameId` variant and an enable flag if needed.
3. The engine, media control and UI do not need to change.

---

## Command line

`ghostfm.exe` is the graphical app (no console window). Console tools live in `ghostfm-cli.exe`:

```
ghostfm.exe                              # graphical interface
ghostfm.exe --version                    # prints the version
ghostfm-cli.exe --version                # prints the version
ghostfm-cli.exe --install-cs2            # installs the CS2 GSI config
ghostfm-cli.exe --self-test              # checks HUD templates, DXGI capture, CS2 GSI server -> engine
ghostfm-cli.exe --gsmtc-test             # really pauses/resumes a Windows media session (restores its state)
ghostfm-cli.exe --hud-watch [seconds]    # watches the Valorant HUD read-only and saves frames on state changes
ghostfm-cli.exe --help
```

Both executables live in `target\release\` and share the same Rust library (`src/lib.rs`).

## Build & test

Requirements: stable Rust toolchain on Windows 10/11.

```
cargo test
cargo build --release
```

Release binaries: `target\release\ghostfm.exe` (GUI) and `target\release\ghostfm-cli.exe` (console).

Covered by the 114 tests: engine (all scenarios), CS2 parser/detector, CS2 config detection and install (including legacy config cleanup), Valorant HUD -> events mapping, HUD state machine (20 real reference frames), GSMTC controller (readable names), capture/HDR tonemap, UI and log translations (including a source scan for missing keys), update version comparison and GitHub release redirect parsing.

### Releases (GitHub Actions)

Every push on `main` runs the **CI** workflow (`.github/workflows/ci.yml`: tests + release build on `windows-latest`).

Releases are fully automated by the **Release** workflow (`.github/workflows/release.yml`): pushing a version tag (which must match the version in `Cargo.toml`) runs the tests, builds the release binaries, packages the **portable zip**, builds the **Windows installer** with Inno Setup (`packaging/ghostfm.iss`), and publishes the GitHub release with:

- `GhostFM-<tag>-windows-x64-setup.exe` (installer)
- `GhostFM-<tag>-windows-x64-portable.zip` (portable)
- `ghostfm.exe` and `ghostfm-cli.exe` (raw binaries, used by auto-update)
- `SHA256SUMS.txt` (SHA-256 of every file above)

```
git tag -a v0.2.0 -m "GhostFM v0.2.0"
git push origin v0.2.0
```

---

## Limitations & safety

- Windows only (GSMTC is the official Windows media-key API).
- Only controls apps that expose Windows media sessions (Spotify, browsers, Apple Music, etc.).
- Valorant: detection relies on the HUD. If Riot changes the interface significantly, the vendored part in `src/valorant_hud/` will need an update (fixture tests help spot it).
- CS2: the server only listens on `127.0.0.1`. If port 32123 is taken, the UI shows the error.
- No memory access, no DLL injection, no hooks, no game log reading, no external network traffic.

---

## Credits

- Valorant HUD detection: [secondjb/valorant-hushed](https://github.com/secondjb/valorant-hushed), MIT license. See `THIRD_PARTY_NOTICES.md` and `LICENSE-HUSHED-MIT.txt`.
- Everything else in GhostFM: MIT license, see `LICENSE`.
