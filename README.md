# 原神圣遗物树脂模拟器

A native Simplified Chinese desktop simulator built with Rust, `eframe`, and `egui`.
It estimates the discrete 20-Resin cost of farming a five-piece artifact build while
preserving the complete drop, enhancement, candidate, Strongbox, and optional off-set
workflow.

## Build, run, and validate

```text
cargo run
cargo fmt --check
cargo test --all-targets --all-features
cargo clippy --all-targets --all-features -- -D warnings
cargo build --release
git diff --check
```

The automated suite is headless and does not require a display server or the live API.
The optimized build is the strongest automated substitute for manually opening the
native window; final visual behavior should still be checked on a desktop when one is
available. The application bundles Noto Sans CJK SC so Chinese labels render independently
of fonts installed on the host system. The font is licensed under the SIL Open Font License
1.1; see `assets/fonts/OFL.txt`.

## Model boundaries

- Each highest-level domain claim costs 20 Resin and gives one five-star artifact, with
  a 6.5% chance of a second one. Set and slot are independent 50% and 20% choices.
- Main-stat distributions, weighted substat selection without replacement, three-line
  versus four-line starts, four equally likely 70/80/90/100% roll tiers, enhancement,
  candidate thresholds, and whole-build combination feasibility are built into the
  application. The online catalog can change names and domain/set relationships only;
  it cannot change these probability rules.
- Strongbox exchanges three unenhanced five-stars for one target-set artifact, recurse
  while possible, cost no Resin, and carry the remainder between claims. Enhanced
  artifacts never become material.
- One configured +20 off-set artifact can occupy one slot. Its entered substats are
  actual displayed values and contribute to the normalized whole-build baselines.
- Identical configuration, trial count, and seed use deterministic per-trial streams.
  Canceled work is never published as a completed statistical report.

The simulator intentionally does not model artifact EXP, Mora, lower-rarity fodder,
Resin regeneration, damage or set effects, Sanctifying Elixir, custom artifacts,
rerolling, multiple off-set pieces, login, cloud sync, web/mobile targets, or the
in-game Strongbox set-availability restriction.

## Catalog and configuration storage

The bundled Simplified Chinese catalog is always available. A refresh uses finite-timeout
background requests to `genshin-db-api`; valid results are atomically cached, while
invalid responses, timeouts, corrupt caches, and first-launch offline use fall back
without replacing a usable catalog.

The latest **valid** form configuration is stored as a versioned
`configuration.json` beside the catalog cache in the operating system's conventional
per-user application-data directory. Missing, corrupt, or incompatible configuration
files safely restore the defaults. The active form is snapshotted when a simulation
starts, so editing the form or starting/canceling another job cannot mix progress or
results between configurations.
