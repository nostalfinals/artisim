# Implementation Plan: Genshin Impact Artifact Resin Simulator

## References
- Specification: `SPEC.md`
- UI reference: `reference-ui.png`

## Progress
- [x] Slice 1 — Run a main-stat-only Resin simulation from the desktop app
- [x] Slice 2 — Target and validate whole-build enhanced substat baselines
- [x] Slice 3 — Complete a target with one configured off-set artifact
- [x] Slice 4 — Recycle rejected five-stars through the Artifact Strongbox
- [x] Slice 5 — Refresh the catalog online with cache and bundled fallback
- [ ] Slice 6 — Deliver the complete resilient desktop workflow

## Current codebase state
- The Git repository has no commits and no production source, package manifest, tests, or repository-specific instructions.
- The approved specification and the 1717×1564 PNG layout reference are under `docs/agent-tasks/artifact-resin-simulator/`.
- Implementation must establish the Rust project structure and conventions. Core mechanics must remain independent of `egui` so they can be verified in a headless environment.
- All current files are planning artifacts; preserve them as implementation references.

## Execution roadmap

```mermaid
flowchart TD
    S1["Slice 1<br/>Main-stat Resin simulation"]
    S2["Slice 2<br/>Enhanced substat baselines"]
    S3["Slice 3<br/>One off-set artifact"]
    S4["Slice 4<br/>Artifact Strongbox"]
    S5["Slice 5<br/>Online catalog and cache"]
    S6["Slice 6<br/>Complete desktop workflow"]

    S1 --> S2
    S1 --> S5
    S2 --> S3
    S2 --> S4
    S3 --> S6
    S4 --> S6
    S5 --> S6
```

## Slices

### Slice 1 — Run a main-stat-only Resin simulation from the desktop app
**Status:** Complete

**Outcome**
A user can launch the native application, select a domain, one of its two sets, and legal main stats for all five slots from a bundled catalog, then run a seeded main-stat-only Monte Carlo simulation and see Resin statistics without freezing the interface.

**Scope**
- Initialize a Rust package with a library for domain/simulation logic and a thin `eframe` native binary.
- Add typed models for artifact set, domain, slot, main stat, target configuration, trial request, progress, cancellation, and completed statistics.
- Centralize the approved domain-drop, slot, main-stat, and Resin constants. Use weighted sampling code shared by later slices rather than temporary simplified branches.
- Ship a valid Simplified Chinese catalog snapshot containing the highest-level permanent artifact domains and their two five-star sets.
- Implement configuration validation for domain/set relationships and slot/main-stat legality.
- Implement deterministic per-trial RNG derivation, domain claims, first matching piece per required slot, trial completion, aggregation, quantiles, mean claims, and mean uncertainty.
- Run simulation outside the GUI thread with progress and cancellation. Do not publish a canceled run as complete.
- Provide a minimal dark GUI for catalog selection, five main-stat rows, trial count, optional seed, run/cancel controls, validation state, progress, and statistics.
- Add deterministic and distribution tests for set, slot, main-stat, extra-five-star, completion, aggregation, and cancellation behavior.

**Implementation notes**
- Resolve current `eframe/egui`, RNG, serialization, and concurrency APIs from their documentation before choosing crate versions.
- Keep random draw order explicit and stable. Derive trial streams from the user seed and trial index so worker scheduling cannot affect output.
- Percentages whose displayed decimal form is rounded should be represented as exact integer weights where possible.
- Keep UI tests focused on state transitions and behavior, not human-readable wording or pixel layout.
- The bundled catalog format should already match the validated internal catalog format needed by Slice 5.

**Validation**
- `cargo fmt --check` — verifies the new Rust project is formatted.
- `cargo test --all-targets` — proves deterministic generation, main-stat-only completion, aggregation, cancellation state, and headless app-state behavior.
- `cargo clippy --all-targets --all-features -- -D warnings` — catches correctness and API-usage issues across library and native target.
- `cargo build` — proves the native application links in the current environment; it does not visually inspect a live window.

**Dependencies**
- None.

**Result**
- Completed work: Added the Rust library/core, native `eframe` app, validated Simplified Chinese bundled catalog, main-stat legality checks, deterministic per-trial simulation, Resin aggregation, progress/cancellation state, dark two-column UI, and Slice 1 integration/distribution tests.
- Validation: `cargo fmt --all -- --check`, `cargo test --all-targets`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo build`, and `git diff --check` passed.
- Independent review: Round 1 found F1 (the bundled catalog omitted two current permanent domains); added `月童的库藏` and `霜凝的机枢` with their two sets. Round 2 verified F1 fixed and found no repair-induced findings. Native GUI behavior was not manually exercised because the environment is headless.
- Deviations: None.

### Slice 2 — Target and validate whole-build enhanced substat baselines
**Status:** Complete

**Outcome**
A user can select substats, enter fractional roll baselines, receive a deterministic reachability decision, and simulate actual visible-fourth-stat candidate filtering and +20 outcomes until some cross-slot candidate combination meets every baseline.

**Scope**
- Add fixed-point or rational representations for the ten substat values, roll normalization, four value tiers, and selected baselines so boundary comparisons do not depend on binary floating-point rounding.
- Implement weighted substat-type generation without replacement and main-stat exclusion.
- Implement domain three-line/four-line generation, visible locked fourth types, +4 unlock behavior, uniform upgrade targeting, and +20 enhancement.
- Implement per-slot first-piece behavior and the post-fill one-of-selected or two-of-selected candidate thresholds, including generated-order semantics within a claim.
- Retain enhanced candidates and implement exact cross-slot combination feasibility. Add semantics-preserving Pareto pruning only if needed for bounded memory and performance.
- Implement deterministic preflight reachability over legal four-line and three-line +20 outcomes, including competing selected stats and main-stat exclusions.
- Extend the GUI with all ten substat checkboxes, fractional roll inputs, normalized totals, actionable validation failures, and extreme-rarity warnings.
- Add fixed-seed fixtures, boundary tests, known impossible/possible configurations, complementary-candidate cases, and statistical tests for type weights, initial-line rates, tier rates, and upgrade targeting.

**Implementation notes**
- Treat the fourth type of a three-line artifact as visible for candidate filtering but valueless until +4.
- A selected stat's simulated contribution can be compared in normalized roll units, but off-set support in the next slice requires one canonical conversion between actual values and roll units.
- Build the reachability checker from generated per-slot attainable contribution states or an equivalent exact dynamic program. Do not infer impossibility from simulation timeouts.
- Candidate dominance is vector dominance over selected normalized substats within the same slot. Preserve candidates when neither dominates the other.
- Completion checks should run after each enhanced candidate and before another Resin claim is consumed.

**Validation**
- `cargo test --all-targets substat` — verifies generation, visibility, unlocking, enhancement tiers, candidate thresholds, and roll conversion.
- `cargo test --all-targets feasibility` — verifies exact rejection and acceptance around structural and theoretical limits.
- `cargo test --all-targets combination` — proves complementary candidates satisfy vector baselines and pruning preserves completion.
- `cargo test --all-targets simulation` — verifies fixed-seed end-to-end trials with substat targets.
- `cargo fmt --check && cargo clippy --all-targets --all-features -- -D warnings` — verifies quality across the expanded core and UI.

**Dependencies**
- Slice 1.

**Result**
- Completed work: Added exact rational substat baselines and roll normalization, weighted ten-stat generation with main-stat exclusion, three-/four-line +20 enhancement, visible locked-fourth candidate filtering, retained cross-slot candidate combination search, deterministic finite-roll reachability validation, rare-target warnings, and the ten-substat GUI controls while preserving the Slice 1 main-stat-only seeded path.
- Validation: `cargo fmt --check`, `cargo test --all-targets substat`, `cargo test --all-targets feasibility`, `cargo test --all-targets combination`, `cargo test --all-targets simulation`, `cargo test --all-targets`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo build`, and `git diff --check` passed. High ten-stat reachability and large-baseline boundary regressions also passed.
- Independent review: Round 1 found F1 (reachability state explosion), F2 (lexicographic rational ordering), and F3 (large-baseline overflow). Round 2 verified F2/F3 and required more F1 bounds; it found F4 (zero-contribution slots). Round 3 verified F2–F4 repairs but retained F1 latency and found F5 (Clippy). Added minimum-roll/remaining-capacity bounds and count-based memoized search, numeric rational ordering and checked scaling, unchanged-slot traversal, and the Clippy repair. Final local validation passed; post-Round-3 repairs were not independently re-reviewed because the three-round review limit was reached. Final dispositions: F1/F2/F3/F4/F5 fixed.
- Deviations: None.

### Slice 3 — Complete a target with one configured off-set artifact
**Status:** Complete

**Outcome**
A user can designate one slot as an existing off-set +20 five-star, enter its actual displayed substat values, and simulate only the remaining four target-set slots with the off-set contribution included in feasibility and completion.

**Scope**
- Add optional off-set configuration with slot, legal main stat, four unique substat types, and actual numeric values.
- Validate main/substat conflicts, duplicate types, non-negative values, and per-stat theoretical single-artifact maxima without requiring an exact discrete roll decomposition.
- Convert entered values to the same internal normalized representation used by simulated candidates.
- Remove exactly the selected slot from acquisition, empty-slot tracking, candidate combination dimensions, and main-stat-only completion.
- Include the off-set vector in both deterministic reachability and every runtime completion check.
- Add an egui editor that makes the one-off-set limit and the excluded target slot explicit.
- Test every slot exclusion, conversion boundaries, structural errors, off-set-only baseline contributions, and targets that become reachable or unreachable after applying the off-set.

**Implementation notes**
- Preserve entered user values for display and persistence; derive normalized internal values separately.
- A stat absent from the off-set contributes zero. Off-set main stats never contribute to baselines.
- Ensure disabled off-set editor state cannot leak into validation or simulation.

**Validation**
- `cargo test --all-targets off_set` — verifies input validation, value conversion, slot exclusion, and completion contributions.
- `cargo test --all-targets feasibility` — verifies four-piece reachability with off-set residual baselines.
- `cargo fmt --check && cargo clippy --all-targets --all-features -- -D warnings` — checks the integrated configuration and GUI state.

**Dependencies**
- Slice 2.

**Result**
- Completed work: Added optional validated off-set artifacts with actual-value preservation and exact normalized conversion, four-slot acquisition and candidate-combination handling, off-set-aware reachability and runtime completion, disabled-editor isolation, and the Chinese egui editor. Added structural, boundary, every-slot, residual-feasibility, contribution, disabled-state, and overflow regression tests.
- Validation: `cargo test --all-targets off_set` (9 tests), `cargo test --all-targets feasibility` (6 tests), `cargo test --all-targets` (32 tests), `cargo fmt --all -- --check`, `cargo clippy --all-targets --all-features -- -D warnings`, and `git diff --check f5d94b6` passed. Native GUI behavior was not manually exercised because the environment is headless.
- Independent review: Round 1 found F1 (malformed i128-min-denominator input could panic) and F2 (high-precision residual subtraction could falsely reject a reachable target). Fixed both with overflow-safe rational construction/reduced subtraction and regression tests. Round 2 independently verified F1 and F2 and found no repair-induced findings. Final dispositions: F1/F2 fixed.
- Deviations: None from the approved Slice 3 behavior. Corrected the pre-existing theoretical single-artifact bound to six maximum-tier rolls (one initial roll plus five upgrades), rather than the overly broad nine-total-roll bound, so off-set value validation follows the approved artifact rules.

### Slice 4 — Recycle rejected five-stars through the Artifact Strongbox
**Status:** Complete

**Outcome**
When enabled, every unenhanced five-star is accumulated and recursively exchanged three-for-one into the target set, with Strongbox-specific initial-line rates and leftovers carried between Resin claims.

**Scope**
- Add the optional persistent Strongbox material count to each trial.
- Route non-target-set artifacts, wrong-main-stat target pieces, and rejected target candidates into the pool only when enabled.
- Generate target-set Strongbox output with equal slots, normal main/substat rules, and the approved 66%/34% three-line/four-line distribution.
- Process output through the same per-slot empty-state, candidate, enhancement, retention, and completion flow as domain output.
- Recycle rejected output until fewer than three materials remain; preserve the remainder for later claims.
- Ensure enhanced artifacts can never re-enter the pool and Strongbox claims never add Resin.
- Add the toggle and concise material/Strongbox diagnostics to the running-state model where useful.
- Test disabled behavior, material categories, exact 3-to-1 accounting, recursive chains, remainder carry-over, output initial-line distribution, and completion during a Strongbox chain.

**Implementation notes**
- Use one artifact-processing function for domain and Strongbox products, parameterized by source-specific set and initial-line distributions.
- Check completion immediately after enhancing Strongbox output so the simulator does not consume additional materials after the target has already been met.
- The loop strictly decreases material count by two for each rejected exchange, so no arbitrary recursion limit is required.

**Validation**
- `cargo test --all-targets strongbox` — passed (7 focused Slice 4 tests).
- `cargo test --all-targets simulation` — passed.
- `cargo test --all-targets` — passed (39 tests).
- `cargo fmt --all -- --check`, `cargo clippy --all-targets --all-features -- -D warnings`, and `git diff --check` — passed.

**Result**
- Completed work: Added the Strongbox toggle to target and application state, 66%/34% Strongbox artifact generation, persistent per-trial material accounting, shared artifact routing/enhancement/completion processing, recursive exchanges with remainder carry-over, off-set-aware processing, and headless distribution, accounting, seeded, UI-state, and integration tests.
- Independent review: Round 1 completed cleanly with no admissible findings. The reviewer confirmed routing, recursive recycling, completion, off-set interaction, Resin accounting, deterministic behavior, and scope; GUI rendering and controlled artifact-sequence injection were not exercised in the headless review.
- Deviations: None.

**Dependencies**
- Slice 2.

### Slice 5 — Refresh the catalog online with cache and bundled fallback
**Status:** Complete

**Outcome**
The application refreshes Simplified Chinese highest-level artifact domains and their two sets from `genshin-db-api`, atomically caches valid data, and starts with usable data after timeouts, invalid responses, corrupt cache, or first-launch offline use.

**Scope**
- Add a narrow HTTP client and third-party response DTOs isolated from the internal catalog model.
- Fetch the artifact and domain resources needed to identify highest-level artifact stages, two five-star rewards, stable IDs, and Simplified Chinese names.
- Normalize multiple stages of the same entrance to the highest level and strictly validate domain/set relationships before publishing a catalog.
- Perform refreshes outside the GUI thread with finite connect/request timeouts and explicit success/failure state.
- Add versioned local cache envelopes, atomic temporary-file replacement, update metadata, and bundled-snapshot fallback.
- Resolve an OS-conventional application data directory without platform-specific business rules.
- Show refresh state and the active catalog's cached timestamp or bundled status without blocking simulation based on already loaded data.
- Add HTTP fixture tests for valid data, upstream schema errors, incomplete rewards, duplicate records, timeouts, and preservation of the last valid cache. Add filesystem tests for missing, corrupt, incompatible, and atomically replaced caches.

**Implementation notes**
- Do not make automated tests depend on the live API. Use a local mock server and checked-in minimal response fixtures.
- Remote data must never modify probability constants or simulation rules.
- Keep the currently loaded catalog active until a replacement has fully fetched, parsed, normalized, and validated.
- If upstream data cannot establish exactly two five-star sets for a domain, omit that domain rather than guessing.

**Validation**
- `cargo test --all-targets catalog` — verifies parsing, normalization, highest-stage selection, and relationship validation from fixtures.
- `cargo test --all-targets cache` — verifies atomic persistence and all fallback paths using temporary directories.
- `cargo test --all-targets refresh` — verifies nonblocking success, timeout, invalid-response, and last-known-good behavior against a mock server.
- `cargo fmt --check && cargo clippy --all-targets --all-features -- -D warnings` — checks networking, persistence, and GUI message handling.

**Result**
- Completed work: Added isolated genshin-db-api DTO parsing and a finite-timeout blocking HTTP client, highest-stage artifact-domain normalization with strict two-five-star-set relationship checks, versioned atomic cache envelopes, conventional per-user cache paths, bundled/cache startup fallback, and asynchronous app refresh status/metadata integration. Added checked-in fixtures and headless mock-server tests for schema validation, incomplete/duplicate stages, timeout/status failures, cache corruption/version fallback, atomic replacement, last-known-good preservation, and background refresh.
- Validation: `cargo fmt --all -- --check`, `cargo test --all-targets catalog`, `cargo test --all-targets cache`, `cargo test --all-targets refresh`, `cargo test --all-targets`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo build`, and `git diff --check` passed. The live API was manually sanity-checked without making automated tests depend on it. GUI rendering and Windows/macOS filesystem behavior were not manually exercised in the headless Linux environment.
- Independent review: Round 1 found F1 (flat stage identity fallback), F2 (malformed stages discarded before duplicate/highest validation), and F3 (relative XDG cache paths); fixed all three within Slice 5. Round 2 independently verified F1/F2/F3 and found no repair-induced findings; the review closed cleanly.
- Finding dispositions: F1 fixed by requiring explicit flat entrance identity; F2 fixed by propagating malformed-stage state to entrance normalization; F3 fixed by requiring non-empty absolute environment paths before fallback. No unresolved findings.
- Deviations: None.

**Dependencies**
- Slice 1.

### Slice 6 — Deliver the complete resilient desktop workflow
**Status:** Complete

**Outcome**
The finished Chinese desktop workflow coherently exposes domain, main-stat, substat, off-set, Strongbox, simulation, persistence, validation, and result behavior in the approved dark two-column layout.

**Scope**
- Integrate the independently added feature routes and remove any interim UI that duplicates or bypasses the final configuration model.
- Arrange the interface using `reference-ui.png` as a visual guide: compact slot controls and target options in one area, selected substat baselines in another, and clear run/results state.
- Persist the latest valid user configuration in a versioned file under the application data directory, with safe defaults for missing, corrupt, or incompatible state.
- Ensure edits invalidate stale result attribution, validation errors prevent launch, running jobs use an immutable configuration snapshot, and cancel/restart cannot mix progress or results from different jobs.
- Add practical numeric bounds for trial-count inputs and responsive progress update throttling without changing simulation semantics.
- Review accessibility of labels, contrast, disabled states, keyboard navigation available through egui controls, and high-DPI resizing.
- Add integrated state-machine and regression tests covering main-only, substat, off-set, Strongbox, online/offline catalog, persistence, cancellation, and reproducibility paths.
- Document build/run/test commands and the application's probability and feature boundaries in the repository README without adding unapproved features.

**Implementation notes**
- Do not write tests against exact user-facing wording, visual pixel positions, or log text. Assert underlying state, enabled actions, job identity, and persisted values.
- Headless automation cannot judge the rendered window. Use app-state and egui frame-level checks where feasible, and state that limitation in validation results.
- Keep simulations cancellable at least between artifact/claim operations so extremely rare reachable targets do not make cancellation ineffective.
- A canceled job must not replace the last completed report with a statistically censored partial report.

**Validation**
- `cargo test --all-targets --all-features` — runs the full unit, fixture, state, persistence, and integration suite without live services.
- `cargo fmt --check` — verifies repository-wide Rust formatting.
- `cargo clippy --all-targets --all-features -- -D warnings` — enforces warning-free code across all targets and features.
- `cargo build --release` — proves the optimized native desktop binary links; this is the strongest autonomous substitute for manually operating the GUI in the available headless environment.
- `git diff --check` — verifies no whitespace errors remain in code or documentation.

**Result**
- Completed work: Integrated the Chinese dark two-column workflow around the shared target configuration; added versioned atomic per-user configuration persistence with safe fallback; made configuration edits revision-aware; isolated immutable simulation snapshots with job identity, throttled progress, cancellation, and stale-result protection; added bounded trial input, accessible labeled controls, responsive scrolling/resizing, integrated state-machine regressions, and repository README documentation.
- Validation: `cargo fmt --check`, `cargo test --all-targets --all-features` (52 tests), `cargo clippy --all-targets --all-features -- -D warnings`, `cargo build --release`, `git diff --check`, and the required reference-image presence check passed. Automated checks used no live services or display server.
- Independent review: Round 1 found F1 (semantically invalid persisted state was not restored to defaults), F2 (exported mutable input accessors bypassed revision/persistence), and F3 (Windows configuration replacement removed the destination before rename); all were fixed within Slice 6. Round 2 verified F1/F2/F3 and found no repair-induced findings. Round 3 verified the final cancellation race repair and reconfirmed F1/F2/F3; no repair-induced findings remained. No unresolved findings.
- Deviations: None. Native GUI rendering and Windows/macOS runtime behavior were not manually exercised in the headless Linux environment; Windows replacement logic was independently inspected.

**Dependencies**
- Slice 3.
- Slice 4.
- Slice 5.

## Final verification
- Run `cargo test --all-targets --all-features` to verify the complete mechanics, deterministic simulation, validation, Strongbox, off-set, catalog, persistence, and app-state behavior together.
- Run `cargo fmt --check` and `cargo clippy --all-targets --all-features -- -D warnings` to verify repository-wide quality gates.
- Run `cargo build --release` to verify the distributable native target builds in the current environment.
- Run `git diff --check` and confirm `docs/agent-tasks/artifact-resin-simulator/reference-ui.png` remains present.
- Review the implementation against every acceptance criterion in `SPEC.md`; visual fidelity is limited to code/state inspection because final verification must not require a human-operated display server.
