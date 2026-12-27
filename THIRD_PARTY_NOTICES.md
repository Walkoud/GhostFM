# Third-party notices

## valorant-hushed (MIT)

Parts of the Valorant HUD detection under `src/valorant_hud/` and the test
fixtures under `tests/fixtures/` come from:

- Project: https://github.com/secondjb/valorant-hushed
- Author: secondjb
- License: MIT (full text in `LICENSE-HUSHED-MIT.txt`)
- Commit used: `45914be11c87578de07d67b4ffed32f299a49684` (2026-12-25)

Copied files:

- `src/valorant_hud/capture.rs`
- `src/valorant_hud/config.rs`
- `src/valorant_hud/detectors.rs`
- `src/valorant_hud/frame.rs`
- `src/valorant_hud/lockfile.rs`
- `src/valorant_hud/state_machine.rs`
- `src/valorant_hud/assets/templates/digit_*.png`
- `tests/fixtures/*.png` (used only by the unit tests)

Modifications made for this project:

- `detectors.rs`: embedded digit template paths changed from `../assets/templates/`
  to `assets/templates/` to match the vendored folder layout.
- Wrapped in `src/valorant_hud/mod.rs`; modules are re-exported at the crate root.
- The Valorant adapter (`src/games/valorant.rs`) and the media control / GUI /
  CS2 adapter were written for this project and are not part of valorant-hushed.

The original MIT copyright notice and permission notice are retained in
`LICENSE-HUSHED-MIT.txt`.
