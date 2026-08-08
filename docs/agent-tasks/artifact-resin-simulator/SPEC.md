# Specification: Genshin Impact Artifact Resin Simulator

## Status
Approved for implementation.

## Context
Players need to estimate the Resin required to farm a selected five-star artifact set from a domain, with fixed main stats for each slot and minimum whole-build substat baselines after enhancement to +20. Multiplying independent per-piece probabilities is insufficient because completion depends on complementary stats across the build, three-line versus four-line artifacts, candidate-selection rules, an optional off-set piece, and persistent Artifact Strongbox inventory. The application must therefore simulate the complete farming state.

The repository currently has no production code. The application will be a Chinese-language native desktop program written in Rust with `eframe/egui`.

## Goals and non-goals

### Goals
- Configure a highest-level artifact domain, one of its two five-star sets, and a desired main stat for every required slot.
- Express one or more selected whole-build substat baselines in average-roll units.
- Simulate five-star artifact generation, candidate selection, and enhancement to +20 to estimate the Resin distribution until completion.
- Support one existing off-set artifact and an optional recursive three-for-one Artifact Strongbox flow.
- Reject configurations that cannot be generated or cannot satisfy all selected baselines under game rules.
- Refresh the domain and set catalog online while remaining usable when the network or upstream service is unavailable.

### Non-goals
- Do not account for Artifact EXP, Mora, enhancement EXP multipliers, lower-rarity fodder, or real-world Resin regeneration time. Every selected candidate has unlimited enhancement resources.
- Do not calculate set effects, character damage, weapons, talents, teams, or reactions.
- Do not simulate Sanctifying Elixir, custom artifacts, rerolling, or the in-game restrictions on which sets are available in the Artifact Strongbox.
- Do not support multiple off-set pieces, account login, inventory import, cloud sync, web, or mobile targets.
- Do not depend on online services for probability rules or icons.

## Required behavior

### Target configuration
- The user selects a highest-level permanent artifact domain and one of the two five-star sets dropped by that domain.
- Without an off-set artifact, the flower, plume, sands, goblet, and circlet must all belong to the target set. With an off-set artifact, its selected slot is already occupied and only the other four target-set slots are farmed.
- Flower is fixed to flat HP and plume to flat ATK. Sands, goblet, and circlet allow only main stats that can occur on that slot.
- Main-stat values do not contribute to substat baselines.
- The user may select any of the ten five-star substats and enter a positive roll baseline: flat HP, flat ATK, flat DEF, HP%, ATK%, DEF%, Elemental Mastery, Energy Recharge, CRIT Rate, and CRIT DMG.
- Values entered for unselected substats are ignored by candidate filtering, feasibility checks, and completion checks. Selecting no substats is valid; completion then requires only all required set, slot, and main-stat matches.

### Roll semantics
- Each five-star substat value roll independently uses one of four equally likely tiers: 70%, 80%, 90%, or 100% of that stat's maximum tier.
- The five-star maximum tiers are: flat HP 298.75, flat ATK 19.45, flat DEF 23.15, HP% 5.83%, ATK% 5.83%, DEF% 7.29%, Elemental Mastery 23.31, Energy Recharge 6.48%, CRIT Rate 3.89%, and CRIT DMG 7.77%. Internal fixed-point values may retain greater precision than these display values.
- One roll is the arithmetic mean of the four tiers, equal to 85% of the maximum tier. Baselines may be fractional.
- For each selected stat, completion sums the internal substat values of the equipped four or five artifacts and divides by that stat's average-tier value. Rounded display values must not be used for the completion decision.
- Every selected baseline must be met simultaneously.

### Artifact generation and enhancement
- Each highest-level domain claim costs 20 Resin, generates one five-star artifact, and has a 6.5% chance to generate one additional five-star artifact.
- Each domain five-star independently selects either featured set with 50% probability and each of the five slots with equal probability. Main stats use the slot-specific distribution.
- Main-stat distribution is:
  - flower: flat HP; plume: flat ATK;
  - sands: HP%, ATK%, and DEF% at 26.67% each; Energy Recharge and Elemental Mastery at 10% each;
  - goblet: HP% at 19.25%, ATK% at 19.25%, DEF% at 19%, each of the seven elemental DMG bonuses and Physical DMG Bonus at 5%, and Elemental Mastery at 2.5%;
  - circlet: HP%, ATK%, and DEF% at 22% each; CRIT Rate, CRIT DMG, and Healing Bonus at 10% each; and Elemental Mastery at 4%.
- Substat types are sampled without replacement and exclude the main-stat type. Weights are 6 each for flat HP/ATK/DEF, 4 each for HP%/ATK%/DEF%/Elemental Mastery/Energy Recharge, and 3 each for CRIT Rate/CRIT DMG.
- A domain five-star starts with three unlocked substats at 80% probability or four at 20% probability. A three-line artifact has its fourth substat type predetermined and visible at +0, but that stat receives its initial value only when unlocked at +4.
- A four-line artifact upgrades one uniformly selected substat at +4, +8, +12, +16, and +20, for five upgrades. A three-line artifact unlocks the fourth substat at +4 and upgrades one uniformly selected substat at +8, +12, +16, and +20, for four upgrades.
- Every initial substat value and every enhancement increment independently uses one of the four equally likely tiers.

### Enhancement candidate policy
- Domain drops from the non-target set are never enhanced.
- For each target slot that has no completed artifact yet, the first artifact matching target set, slot, and main stat is enhanced to +20 regardless of its substats and fills that slot.
- Once a slot has been filled, a later target-set artifact with the correct slot and main stat is enhanced only if its four visible +0 substat types pass the candidate threshold: at least one selected type when one or two stats are selected, or at least two selected types when three or more stats are selected. A visible but locked fourth type on a three-line artifact counts toward this threshold.
- Artifacts in the same claim are processed in generated order, so the first may fill an empty slot and later artifacts for that slot immediately use the strict threshold.
- No additional check estimates whether an unenhanced candidate could outperform the current artifact.
- Every selected candidate is simulated directly to +20 and retained permanently. Enhanced artifacts never become Strongbox material.
- The simulator searches retained candidates across slots. A trial completes as soon as one artifact per required slot, plus the optional off-set artifact, can meet every selected baseline simultaneously.
- An implementation may prune candidates strictly dominated by another candidate in the same slot only when doing so cannot change combination feasibility or the completion point.

### Artifact Strongbox
- The Artifact Strongbox is optional. When disabled, unenhanced five-star artifacts leave the simulation.
- When enabled, every unenhanced five-star enters a persistent material pool, including non-target-set drops, wrong-main-stat target pieces, and target pieces rejected by the candidate threshold.
- Every three materials are consumed to generate one target-set five-star artifact. The target set is treated as Strongbox-eligible regardless of its in-game availability.
- Strongbox output selects each slot with equal probability and otherwise uses the normal five-star main-stat and substat rules, except that three-line and four-line probabilities are 66% and 34%, respectively.
- Strongbox output passes through the same empty-slot and candidate policy. Enhanced output is retained; rejected output returns to the material pool. Processing repeats until fewer than three materials remain, and the remainder carries into the next domain claim.
- Strongbox processing consumes no Resin.

### Off-set artifact
- At most one off-set artifact may be enabled and assigned to one slot. That slot is removed from simulated acquisition.
- The artifact is configured as a +20 five-star with a legal main stat and four distinct substat types that do not duplicate the main-stat type. Its set is not configured.
- Each substat is entered as the final value visible in game, not in roll units. Values must be non-negative and no greater than the theoretical single-artifact +20 maximum.
- Off-set values are converted with the corresponding average-tier values and included in whole-build totals. They need not match an exact discrete combination of roll tiers because displayed game values are rounded.

### Validation
- Before simulation, validate required selections, slot/main-stat legality, off-set structure, selected baselines, and numeric ranges.
- Deterministically decide whether some legal combination of the remaining four or five +20 five-star artifacts can satisfy all selected baselines after the off-set contribution. The check must account for main/substat conflicts, four distinct substat slots per artifact, initial substat count, available enhancement rolls, and competition among selected stats for finite rolls.
- An unreachable configuration must not start and must identify the conflicting stat or constraint.
- A reachable but extremely rare configuration may produce a warning. Failure to observe success in a finite Monte Carlo run must never be reported as mathematical impossibility.

### Simulation and results
- Use Monte Carlo simulation over the complete sequence of domain claims, inventory changes, enhancement, combination checks, and optional Strongbox processing.
- The default is 100,000 independent trials. The user may enter a positive trial count and an optional random seed.
- Identical configuration, trial count, and seed must produce identical statistics regardless of background scheduling.
- Simulation runs outside the GUI thread, reports progress, keeps the interface responsive, and can be canceled. Canceled samples must not be published as a completed result; the previous completed result may remain visible.
- Completed results show at least mean Resin, median Resin, 75th and 90th percentile Resin, mean domain claims, completed trial count, and either the standard error or a 95% confidence interval for mean Resin.
- Resin is measured in discrete 20-Resin claims. Condensed Resin does not alter the result.

### Online catalog and persistence
- The application fetches Simplified Chinese artifact and domain data from `genshin-db-api` and accepts only records validated as highest-level artifact domains with two identifiable five-star sets.
- Online catalog data may update domains, sets, and Chinese names only. It cannot modify the built-in probability model.
- A fully validated successful response is written atomically to a local cache. Invalid or incomplete responses must not overwrite a usable cache.
- On network failure, use the latest valid cache. On first launch without network access, use a bundled catalog snapshot. The UI indicates the current catalog's update time or bundled status.
- Network requests must not block the GUI and must have finite timeouts.
- The latest valid configuration and catalog cache are stored in the operating system's conventional per-user application data directory. Corrupt or incompatible files fall back safely instead of preventing startup.

### Desktop UI
- Use `reference-ui.png` as inspiration for a dark, information-dense two-column layout, not as a pixel-perfect target.
- The primary configuration area clearly groups domain/set selection, the five slot main stats, off-set configuration, and Strongbox control. The substat area presents selection and roll baseline together. The result area presents running state, validation errors, warnings, and statistics.
- Catalog refresh and long simulations must not block unrelated interface interactions.

## Design decisions
- Use Rust, `eframe/egui`, and a native desktop entry point. Probability, validation, and simulation logic remain separate from GUI state and testable without a display server.
- Keep all probability rules centralized and built in. Remote responses cannot inject or override probabilities.
- Use a seeded pseudorandom number generator and deterministically derive independent trial streams so reproducibility remains compatible with safe parallel execution.
- Determine completion through multi-stat candidate-combination feasibility, not a weighted score or greedy replacement.
- Parse remote data into a validated internal domain model; the GUI and simulation core do not depend directly on third-party JSON shapes.

## Constraints
- The application must not require an account, token, non-public credential, or continuous network connection.
- Core and application-state tests must run without a graphical display server.
- Windows, Linux, and macOS paths must not rely on platform-specific business logic; automated verification targets the current Linux environment.
- The reference image is a local implementation aid and is not loaded from the network at runtime.

## Acceptance criteria
- The application starts from the bundled snapshot, allows domain, target-set, and legal main-stat selection, and completes a main-stat-only simulation.
- Fixed-seed fixtures exactly reproduce artifact drops, three-line/four-line state, fourth-substat unlocking, enhancement, and Resin totals.
- Statistical generation tests match model constants and four-tier rolls within defined tolerances.
- Candidate selection transitions per slot: the first matching artifact fills an empty slot unconditionally, then later artifacts use the selected-type threshold.
- Combination search recognizes multi-stat targets that require complementary artifacts and is not misled by a greedy single score.
- Unreachable configurations are rejected before simulation, while reachable configurations near theoretical maxima are not rejected as impossible.
- Enabling an off-set piece removes exactly that slot from farming and correctly adds its entered substats to build totals.
- Enabling Strongbox follows material consumption, target-set output, recursive recycling, and remainder carry-over rules; disabling it produces no Strongbox artifacts.
- Repeating the same configuration, count, and seed produces the same result. Background simulation can be canceled without publishing incomplete statistics.
- A valid online catalog replaces the cache; timeout, invalid response, and corrupt cache cases all fall back to usable data.
- Formatting, Clippy, all automated tests, and native desktop compilation succeed.
