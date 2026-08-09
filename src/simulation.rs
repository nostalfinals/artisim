use std::ops::Range;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::thread;
use std::time::{Duration, Instant};

use rand::{RngExt, SeedableRng, rng, rngs::StdRng};

use crate::catalog::{ArtifactDomain, ArtifactSetId, Catalog};
use crate::config::{
    MainStat, OffSetArtifact, Slot, TargetConfig, TrialRequest, ValidationError,
    validate_target_config, validate_trial_request,
};
use crate::constants::{
    ARTIFACT_FOUR_LINE_WEIGHT, ARTIFACT_LINE_TOTAL_WEIGHT, ARTIFACT_THREE_LINE_WEIGHT,
    DOMAIN_SET_WEIGHTS, DOMAIN_SLOT_WEIGHTS, EXTRA_FIVE_STAR_TOTAL_WEIGHT, EXTRA_FIVE_STAR_WEIGHT,
    MAX_THREAD_COUNT, RESIN_PER_CLAIM, STRONGBOX_ARTIFACT_FOUR_LINE_WEIGHT,
    STRONGBOX_ARTIFACT_THREE_LINE_WEIGHT, SUBSTAT_ROLL_TIER_TOTAL_WEIGHT, SUBSTAT_TYPE_WEIGHTS,
    main_stat_weights,
};
use crate::feasibility::combination_feasible_with_off_set;
use crate::substats::{Rational, RollTier, Substat, SubstatBaselines, SubstatRollVector};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SubstatRoll {
    stat: Substat,
    roll_score: u16,
    roll_count: u8,
}

impl SubstatRoll {
    pub const fn stat(self) -> Substat {
        self.stat
    }

    pub const fn roll_score(self) -> u16 {
        self.roll_score
    }

    pub const fn roll_count(self) -> u8 {
        self.roll_count
    }

    pub fn value(self) -> Rational {
        self.stat.value_for_roll_score(self.roll_score)
    }

    pub fn normalized_rolls(self) -> Rational {
        Substat::normalized_rolls_for_score(self.roll_score)
    }

    fn empty(stat: Substat) -> Self {
        Self {
            stat,
            roll_score: 0,
            roll_count: 0,
        }
    }

    fn from_tier(stat: Substat, tier: RollTier) -> Self {
        Self {
            stat,
            roll_score: tier.percent() as u16,
            roll_count: 1,
        }
    }

    fn add_tier(&mut self, tier: RollTier) {
        self.roll_score += tier.percent() as u16;
        self.roll_count += 1;
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArtifactDrop {
    pub set_id: ArtifactSetId,
    pub slot: Slot,
    pub main_stat: MainStat,
    initial_line_count: u8,
    substats: [SubstatRoll; 4],
}

impl ArtifactDrop {
    pub fn initial_line_count(&self) -> u8 {
        self.initial_line_count
    }

    pub const fn main_stat(&self) -> MainStat {
        self.main_stat
    }

    pub fn is_four_line(&self) -> bool {
        self.initial_line_count == 4
    }

    pub fn visible_substats(&self) -> [Substat; 4] {
        std::array::from_fn(|index| self.substats[index].stat())
    }

    pub fn substats(&self) -> &[SubstatRoll; 4] {
        &self.substats
    }

    pub fn substat_roll_score(&self, stat: Substat) -> u16 {
        self.substats
            .iter()
            .find(|roll| roll.stat() == stat)
            .map_or(0, |roll| roll.roll_score())
    }

    pub fn roll_vector(&self) -> SubstatRollVector {
        let mut vector = [0; Substat::COUNT];
        for roll in &self.substats {
            vector[roll.stat().index()] = roll.roll_score();
        }
        vector
    }

    pub fn is_candidate(&self, baselines: &SubstatBaselines) -> bool {
        let threshold = candidate_threshold(baselines.selected_count());
        self.visible_substats()
            .into_iter()
            .filter(|stat| baselines.is_selected(*stat))
            .count()
            >= threshold
    }

    pub fn from_visible_substats(
        set_id: ArtifactSetId,
        slot: Slot,
        main_stat: MainStat,
        initial_line_count: u8,
        visible_substats: [Substat; 4],
    ) -> Result<Self, ArtifactError> {
        if !matches!(initial_line_count, 3 | 4) {
            return Err(ArtifactError::InvalidInitialLineCount);
        }
        for (index, stat) in visible_substats.iter().enumerate() {
            if visible_substats[..index].contains(stat) {
                return Err(ArtifactError::DuplicateSubstat);
            }
            if stat.main_stat() == main_stat {
                return Err(ArtifactError::SubstatMatchesMainStat);
            }
        }
        let initial_count = if initial_line_count == 4 { 4 } else { 3 };
        let substats = std::array::from_fn(|index| {
            if index < initial_count {
                SubstatRoll::from_tier(visible_substats[index], RollTier::Hundred)
            } else {
                SubstatRoll::empty(visible_substats[index])
            }
        });
        Ok(Self {
            set_id,
            slot,
            main_stat,
            initial_line_count,
            substats,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ArtifactError {
    InvalidInitialLineCount,
    DuplicateSubstat,
    SubstatMatchesMainStat,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct StrongboxMaterialPool {
    material_count: u64,
}

impl StrongboxMaterialPool {
    pub const fn new() -> Self {
        Self { material_count: 0 }
    }

    pub const fn material_count(self) -> u64 {
        self.material_count
    }

    pub fn add_materials(&mut self, count: u64) {
        self.material_count = self
            .material_count
            .checked_add(count)
            .expect("strongbox material count must fit in u64");
    }

    pub fn consume_exchange(&mut self) -> bool {
        if self.material_count < 3 {
            return false;
        }
        self.material_count -= 3;
        true
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EnhancedArtifact {
    drop: ArtifactDrop,
}

impl EnhancedArtifact {
    pub fn set_id(&self) -> &ArtifactSetId {
        &self.drop.set_id
    }

    pub const fn slot(&self) -> Slot {
        self.drop.slot
    }

    pub const fn main_stat(&self) -> MainStat {
        self.drop.main_stat
    }

    pub const fn initial_line_count(&self) -> u8 {
        self.drop.initial_line_count
    }

    pub fn substats(&self) -> &[SubstatRoll; 4] {
        &self.drop.substats
    }

    pub fn substat_roll_score(&self, stat: Substat) -> u16 {
        self.drop.substat_roll_score(stat)
    }

    pub fn roll_vector(&self) -> SubstatRollVector {
        self.drop.roll_vector()
    }

    pub fn total_roll_count(&self) -> u8 {
        self.drop
            .substats
            .iter()
            .map(|roll| roll.roll_count())
            .sum()
    }

    pub fn normalized_rolls(&self, stat: Substat) -> Rational {
        Substat::normalized_rolls_for_score(self.substat_roll_score(stat))
    }

    pub fn value(&self, stat: Substat) -> Rational {
        stat.value_for_roll_score(self.substat_roll_score(stat))
    }

    pub fn source_drop(&self) -> &ArtifactDrop {
        &self.drop
    }
}

pub fn candidate_threshold(selected_count: usize) -> usize {
    match selected_count {
        0 => 0,
        1 | 2 => 1,
        _ => 2,
    }
}

pub fn enhance_artifact<R>(rng: &mut R, drop: &ArtifactDrop) -> EnhancedArtifact
where
    R: RngExt + ?Sized,
{
    let mut enhanced = EnhancedArtifact { drop: drop.clone() };
    if enhanced.initial_line_count() == 3 {
        let tier = sample_roll_tier(rng);
        enhanced.drop.substats[3].add_tier(tier);
        for _ in 0..4 {
            upgrade_one_substat(rng, &mut enhanced.drop.substats);
        }
    } else {
        for _ in 0..5 {
            upgrade_one_substat(rng, &mut enhanced.drop.substats);
        }
    }
    enhanced
}

fn upgrade_one_substat<R>(rng: &mut R, substats: &mut [SubstatRoll; 4])
where
    R: RngExt + ?Sized,
{
    let index = rng.random_range(0..4usize);
    let tier = sample_roll_tier(rng);
    substats[index].add_tier(tier);
}

pub fn sample_roll_tier<R>(rng: &mut R) -> RollTier
where
    R: RngExt + ?Sized,
{
    RollTier::ALL[rng.random_range(0..SUBSTAT_ROLL_TIER_TOTAL_WEIGHT as usize)]
}

pub fn sample_substat_types<R>(rng: &mut R, main_stat: MainStat) -> [Substat; 4]
where
    R: RngExt + ?Sized,
{
    let mut choices: Vec<(Substat, u32)> = SUBSTAT_TYPE_WEIGHTS
        .into_iter()
        .filter(|(stat, _)| stat.main_stat() != main_stat)
        .collect();
    std::array::from_fn(|_| {
        let index = sample_weighted_index(rng, &choices);
        let (stat, _) = choices.remove(index);
        stat
    })
}

fn sample_artifact_from_core<R>(
    rng: &mut R,
    core: ArtifactCore,
    four_line_weight: u32,
) -> ArtifactDrop
where
    R: RngExt + ?Sized,
{
    debug_assert_eq!(
        ARTIFACT_THREE_LINE_WEIGHT + ARTIFACT_FOUR_LINE_WEIGHT,
        ARTIFACT_LINE_TOTAL_WEIGHT
    );
    let line_ticket = rng.random_range(0..ARTIFACT_LINE_TOTAL_WEIGHT);
    let initial_line_count = if line_ticket < four_line_weight { 4 } else { 3 };
    let visible_substats = sample_substat_types(rng, core.main_stat);
    let initial_count = if initial_line_count == 4 { 4 } else { 3 };
    let substats = std::array::from_fn(|index| {
        if index < initial_count {
            SubstatRoll::from_tier(visible_substats[index], sample_roll_tier(rng))
        } else {
            SubstatRoll::empty(visible_substats[index])
        }
    });

    ArtifactDrop {
        set_id: core.set_id,
        slot: core.slot,
        main_stat: core.main_stat,
        initial_line_count,
        substats,
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ArtifactCore {
    set_id: ArtifactSetId,
    slot: Slot,
    main_stat: MainStat,
}

fn sample_domain_core<R>(rng: &mut R, domain: &ArtifactDomain) -> ArtifactCore
where
    R: RngExt + ?Sized,
{
    let set_index = sample_weighted_index(rng, &DOMAIN_SET_WEIGHTS);
    let slot_index = sample_weighted_index(rng, &DOMAIN_SLOT_WEIGHTS);
    let slot = Slot::ALL[slot_index];
    let main_stat = sample_weighted(rng, main_stat_weights(slot));
    ArtifactCore {
        set_id: domain.sets()[set_index].id().clone(),
        slot,
        main_stat,
    }
}

pub fn sample_domain_artifact<R>(rng: &mut R, domain: &ArtifactDomain) -> ArtifactDrop
where
    R: RngExt + ?Sized,
{
    let core = sample_domain_core(rng, domain);
    sample_artifact_from_core(rng, core, ARTIFACT_FOUR_LINE_WEIGHT)
}

pub fn sample_strongbox_artifact<R>(rng: &mut R, target_set_id: &ArtifactSetId) -> ArtifactDrop
where
    R: RngExt + ?Sized,
{
    debug_assert_eq!(
        STRONGBOX_ARTIFACT_THREE_LINE_WEIGHT + STRONGBOX_ARTIFACT_FOUR_LINE_WEIGHT,
        ARTIFACT_LINE_TOTAL_WEIGHT
    );
    let slot = Slot::ALL[sample_weighted_index(rng, &DOMAIN_SLOT_WEIGHTS)];
    let main_stat = sample_weighted(rng, main_stat_weights(slot));
    let core = ArtifactCore {
        set_id: target_set_id.clone(),
        slot,
        main_stat,
    };
    sample_artifact_from_core(rng, core, STRONGBOX_ARTIFACT_FOUR_LINE_WEIGHT)
}

pub fn sample_domain_claim<R>(rng: &mut R, domain: &ArtifactDomain) -> Vec<ArtifactDrop>
where
    R: RngExt + ?Sized,
{
    // Keep the claim-level set/slot/main-stat draw order stable. The extra-drop ticket is
    // drawn immediately after the first core, before value-only substat generation.
    let first_core = sample_domain_core(rng, domain);
    let has_extra = rng.random_range(0..EXTRA_FIVE_STAR_TOTAL_WEIGHT) < EXTRA_FIVE_STAR_WEIGHT;
    let second_core = has_extra.then(|| sample_domain_core(rng, domain));
    let mut drops = Vec::with_capacity(if has_extra { 2 } else { 1 });
    drops.push(sample_artifact_from_core(
        rng,
        first_core,
        ARTIFACT_FOUR_LINE_WEIGHT,
    ));
    if let Some(core) = second_core {
        drops.push(sample_artifact_from_core(
            rng,
            core,
            ARTIFACT_FOUR_LINE_WEIGHT,
        ));
    }
    drops
}

fn sample_main_only_claim<R>(rng: &mut R, domain: &ArtifactDomain) -> Vec<ArtifactCore>
where
    R: RngExt + ?Sized,
{
    let first = sample_domain_core(rng, domain);
    let has_extra = rng.random_range(0..EXTRA_FIVE_STAR_TOTAL_WEIGHT) < EXTRA_FIVE_STAR_WEIGHT;
    let mut cores = vec![first];
    if has_extra {
        cores.push(sample_domain_core(rng, domain));
    }
    cores
}

fn sample_weighted_index<R, T>(rng: &mut R, choices: &[(T, u32)]) -> usize
where
    R: RngExt + ?Sized,
{
    assert!(!choices.is_empty(), "weighted choices must not be empty");
    if choices.len() == 1 {
        return 0;
    }
    let total_weight: u32 = choices.iter().map(|(_, weight)| *weight).sum();
    assert!(
        total_weight > 0,
        "weighted choices must have positive weight"
    );
    let mut ticket = rng.random_range(0..total_weight);
    for (index, (_, weight)) in choices.iter().enumerate() {
        if ticket < *weight {
            return index;
        }
        ticket -= *weight;
    }
    unreachable!("a weighted ticket must select an item")
}

fn sample_weighted<R, T>(rng: &mut R, choices: &[(T, u32)]) -> T
where
    R: RngExt + ?Sized,
    T: Copy,
{
    choices[sample_weighted_index(rng, choices)].0
}

#[derive(Clone, Debug)]
pub struct CancellationToken(Arc<AtomicBool>);

impl CancellationToken {
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

impl Default for CancellationToken {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SimulationProgress {
    completed_trials: usize,
    total_trials: usize,
}

impl SimulationProgress {
    pub const fn new(completed_trials: usize, total_trials: usize) -> Self {
        Self {
            completed_trials,
            total_trials,
        }
    }

    pub const fn completed_trials(self) -> usize {
        self.completed_trials
    }

    pub const fn total_trials(self) -> usize {
        self.total_trials
    }

    pub fn fraction(self) -> f32 {
        if self.total_trials == 0 {
            0.0
        } else {
            (self.completed_trials as f64 / self.total_trials as f64) as f32
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompletedStatistics {
    completed_trials: usize,
    mean_resin: f64,
    median_resin: f64,
    p75_resin: f64,
    p90_resin: f64,
    mean_claims: f64,
    standard_error_resin: f64,
}

impl CompletedStatistics {
    pub const fn completed_trials(&self) -> usize {
        self.completed_trials
    }

    pub const fn mean_resin(&self) -> f64 {
        self.mean_resin
    }

    pub const fn median_resin(&self) -> f64 {
        self.median_resin
    }

    pub const fn p75_resin(&self) -> f64 {
        self.p75_resin
    }

    pub const fn p90_resin(&self) -> f64 {
        self.p90_resin
    }

    pub const fn mean_claims(&self) -> f64 {
        self.mean_claims
    }

    pub const fn standard_error_resin(&self) -> f64 {
        self.standard_error_resin
    }
}

#[derive(Clone, Debug)]
pub enum SimulationResult {
    Completed(CompletedStatistics),
    Canceled { completed_trials: usize },
}

impl PartialEq for SimulationResult {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Completed(left), Self::Completed(right)) => left == right,
            (
                Self::Canceled {
                    completed_trials: left,
                },
                Self::Canceled {
                    completed_trials: right,
                },
            ) => left == right,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AggregationError {
    EmptySamples,
}

pub fn aggregate_claims(claims: &[u64]) -> Result<CompletedStatistics, AggregationError> {
    if claims.is_empty() {
        return Err(AggregationError::EmptySamples);
    }

    let mut resin_samples: Vec<f64> = claims
        .iter()
        .map(|claims| *claims as f64 * RESIN_PER_CLAIM as f64)
        .collect();
    resin_samples.sort_by(f64::total_cmp);

    let sample_count = resin_samples.len();
    let sum_resin: f64 = resin_samples.iter().sum();
    let sum_claims: f64 = claims.iter().map(|claims| *claims as f64).sum();
    let mean_resin = sum_resin / sample_count as f64;
    let mean_claims = sum_claims / sample_count as f64;
    let variance = if sample_count > 1 {
        let squared_deviations: f64 = resin_samples
            .iter()
            .map(|resin| (resin - mean_resin).powi(2))
            .sum();
        squared_deviations / (sample_count - 1) as f64
    } else {
        0.0
    };

    Ok(CompletedStatistics {
        completed_trials: sample_count,
        mean_resin,
        median_resin: quantile(&resin_samples, 0.50),
        p75_resin: quantile(&resin_samples, 0.75),
        p90_resin: quantile(&resin_samples, 0.90),
        mean_claims,
        standard_error_resin: variance.sqrt() / (sample_count as f64).sqrt(),
    })
}

fn quantile(sorted_values: &[f64], probability: f64) -> f64 {
    debug_assert!(!sorted_values.is_empty());
    if sorted_values.len() == 1 {
        return sorted_values[0];
    }

    let position = probability * (sorted_values.len() - 1) as f64;
    let lower = position.floor() as usize;
    let upper = position.ceil() as usize;
    if lower == upper {
        sorted_values[lower]
    } else {
        sorted_values[lower]
            + (sorted_values[upper] - sorted_values[lower]) * (position - lower as f64)
    }
}

const TRIAL_STREAM_MULTIPLIER: u64 = 0x9E37_79B9_7F4A_7C15;
const PROGRESS_REPORT_INTERVAL: Duration = Duration::from_millis(50);

pub fn derive_trial_seed(base_seed: u64, trial_index: usize) -> u64 {
    split_mix_64(base_seed.wrapping_add((trial_index as u64).wrapping_mul(TRIAL_STREAM_MULTIPLIER)))
}

fn split_mix_64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut mixed = value;
    mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    mixed ^ (mixed >> 31)
}

pub fn simulate_trial(
    catalog: &Catalog,
    config: &TargetConfig,
    seed: u64,
) -> Result<u64, Vec<ValidationError>> {
    validate_target_config(catalog, config)?;
    let domain = catalog
        .domain(config.domain_id())
        .expect("validated domain must be present");
    let token = CancellationToken::new();
    let mut rng = StdRng::seed_from_u64(seed);
    Ok(simulate_one_trial(&mut rng, domain, config, &token).expect("trial is not canceled"))
}

pub fn run_simulation<F>(
    request: TrialRequest,
    catalog: &Catalog,
    cancellation: &CancellationToken,
    mut report_progress: F,
) -> Result<SimulationResult, Vec<ValidationError>>
where
    F: FnMut(SimulationProgress),
{
    validate_trial_request(catalog, &request)?;
    let domain = catalog
        .domain(request.config().domain_id())
        .expect("validated domain must be present");
    let total_trials = request.trial_count();
    let base_seed = request.seed().unwrap_or_else(random_seed);
    let thread_count = effective_thread_count(request.thread_count(), total_trials);

    report_progress(SimulationProgress::new(0, total_trials));

    // Trials draw from deterministic per-index streams (derive_trial_seed), so a
    // trial's outcome never depends on which worker runs it or on scheduling
    // order. Splitting the index range across workers therefore yields exactly the
    // same completed sample set, and the same aggregate statistics, as a serial
    // run. Avoid reserving hundreds of megabytes before a large job has even
    // observed cancellation; each worker's vector grows naturally.
    let claims = Mutex::new(Vec::with_capacity(total_trials.min(16_384)));
    let completed = AtomicUsize::new(0);
    let finished_workers = AtomicUsize::new(0);

    thread::scope(|scope| {
        for chunk in trial_chunks(total_trials, thread_count) {
            scope.spawn(|| {
                let mut local_claims = Vec::new();
                for trial_index in chunk {
                    if cancellation.is_cancelled() {
                        break;
                    }
                    let trial_seed = derive_trial_seed(base_seed, trial_index);
                    let mut rng = StdRng::seed_from_u64(trial_seed);
                    let Some(trial_claims) =
                        simulate_one_trial(&mut rng, domain, request.config(), cancellation)
                    else {
                        break;
                    };
                    local_claims.push(trial_claims);
                    completed.fetch_add(1, Ordering::Relaxed);
                }
                claims
                    .lock()
                    .expect("claims lock is not poisoned")
                    .extend(local_claims);
                finished_workers.fetch_add(1, Ordering::Relaxed);
            });
        }

        // The calling thread owns progress reporting while the workers run, so
        // the report callback stays on a single thread and never blocks workers.
        let mut last_progress_report = Instant::now();
        while finished_workers.load(Ordering::Relaxed) < thread_count {
            let completed_trials = completed.load(Ordering::Relaxed);
            if completed_trials == total_trials
                || (completed_trials > 0
                    && last_progress_report.elapsed() >= PROGRESS_REPORT_INTERVAL)
            {
                report_progress(SimulationProgress::new(completed_trials, total_trials));
                last_progress_report = Instant::now();
            }
            thread::sleep(PROGRESS_REPORT_INTERVAL);
        }
    });

    let claims = claims.into_inner().expect("claims lock is not poisoned");
    if cancellation.is_cancelled() {
        return Ok(SimulationResult::Canceled {
            completed_trials: claims.len(),
        });
    }

    let statistics = aggregate_claims(&claims).expect("positive trial count has samples");
    Ok(SimulationResult::Completed(statistics))
}

fn simulate_one_trial<R>(
    rng: &mut R,
    domain: &ArtifactDomain,
    config: &TargetConfig,
    cancellation: &CancellationToken,
) -> Option<u64>
where
    R: RngExt + ?Sized,
{
    if config.strongbox_enabled() {
        return simulate_strongbox_trial(rng, domain, config, cancellation);
    }
    if config.substat_baselines().is_empty() {
        return simulate_main_only_trial(rng, domain, config, cancellation);
    }

    let farmed_slots = farmed_slots(config);
    let mut candidates: Vec<Vec<EnhancedArtifact>> =
        (0..farmed_slots.len()).map(|_| Vec::new()).collect();
    let mut claims = 0u64;

    loop {
        if cancellation.is_cancelled() {
            return None;
        }
        claims += 1;
        for artifact in sample_domain_claim(rng, domain) {
            if cancellation.is_cancelled() {
                return None;
            }
            if artifact.set_id != *config.target_set_id()
                || artifact.main_stat != config.main_stats().get(artifact.slot)
            {
                continue;
            }
            let Some(slot_index) = farmed_slots.iter().position(|slot| *slot == artifact.slot)
            else {
                // The configured off-set occupies this slot permanently.
                continue;
            };
            let slot_candidates = &mut candidates[slot_index];
            if slot_candidates.is_empty() || artifact.is_candidate(&config.substat_baselines()) {
                let enhanced = enhance_artifact(rng, &artifact);
                slot_candidates.push(enhanced);
                if retained_candidates_meet_baselines(
                    &candidates,
                    &config.substat_baselines(),
                    config.off_set(),
                ) {
                    return Some(claims);
                }
            }
        }
    }
}

fn simulate_strongbox_trial<R>(
    rng: &mut R,
    domain: &ArtifactDomain,
    config: &TargetConfig,
    cancellation: &CancellationToken,
) -> Option<u64>
where
    R: RngExt + ?Sized,
{
    let farmed_slots = farmed_slots(config);
    let mut candidates: Vec<Vec<EnhancedArtifact>> =
        (0..farmed_slots.len()).map(|_| Vec::new()).collect();
    let mut materials = StrongboxMaterialPool::new();
    let mut claims = 0u64;

    loop {
        if cancellation.is_cancelled() {
            return None;
        }
        claims += 1;
        for artifact in sample_domain_claim(rng, domain) {
            if cancellation.is_cancelled() {
                return None;
            }
            if process_artifact(
                rng,
                artifact,
                config,
                &farmed_slots,
                &mut candidates,
                &mut materials,
            ) {
                return Some(claims);
            }
        }

        while materials.consume_exchange() {
            if cancellation.is_cancelled() {
                return None;
            }
            let artifact = sample_strongbox_artifact(rng, config.target_set_id());
            if process_artifact(
                rng,
                artifact,
                config,
                &farmed_slots,
                &mut candidates,
                &mut materials,
            ) {
                return Some(claims);
            }
        }
    }
}

fn process_artifact<R>(
    rng: &mut R,
    artifact: ArtifactDrop,
    config: &TargetConfig,
    farmed_slots: &[Slot],
    candidates: &mut [Vec<EnhancedArtifact>],
    materials: &mut StrongboxMaterialPool,
) -> bool
where
    R: RngExt + ?Sized,
{
    if artifact.set_id != *config.target_set_id()
        || artifact.main_stat != config.main_stats().get(artifact.slot)
    {
        materials.add_materials(1);
        return false;
    }
    let Some(slot_index) = farmed_slots.iter().position(|slot| *slot == artifact.slot) else {
        materials.add_materials(1);
        return false;
    };

    let slot_candidates = &mut candidates[slot_index];
    if !slot_candidates.is_empty() && !artifact.is_candidate(&config.substat_baselines()) {
        materials.add_materials(1);
        return false;
    }

    slot_candidates.push(enhance_artifact(rng, &artifact));
    retained_candidates_meet_baselines(candidates, &config.substat_baselines(), config.off_set())
}

fn simulate_main_only_trial<R>(
    rng: &mut R,
    domain: &ArtifactDomain,
    config: &TargetConfig,
    cancellation: &CancellationToken,
) -> Option<u64>
where
    R: RngExt + ?Sized,
{
    let farmed_slots = farmed_slots(config);
    if farmed_slots.is_empty() {
        return Some(0);
    }
    let mut filled = vec![false; farmed_slots.len()];
    let mut claims = 0u64;

    loop {
        if cancellation.is_cancelled() {
            return None;
        }
        claims += 1;
        for artifact in sample_main_only_claim(rng, domain) {
            if artifact.set_id == *config.target_set_id()
                && artifact.main_stat == config.main_stats().get(artifact.slot)
                && let Some(slot_index) =
                    farmed_slots.iter().position(|slot| *slot == artifact.slot)
            {
                filled[slot_index] = true;
            }
            if filled.iter().all(|filled| *filled) {
                return Some(claims);
            }
        }
    }
}

fn farmed_slots(config: &TargetConfig) -> Vec<Slot> {
    Slot::ALL
        .into_iter()
        .filter(|slot| {
            config
                .off_set()
                .is_none_or(|off_set| off_set.slot() != *slot)
        })
        .collect()
}

fn retained_candidates_meet_baselines(
    candidates: &[Vec<EnhancedArtifact>],
    baselines: &SubstatBaselines,
    off_set: Option<&OffSetArtifact>,
) -> bool {
    let vectors: Vec<Vec<SubstatRollVector>> = candidates
        .iter()
        .map(|slot| slot.iter().map(EnhancedArtifact::roll_vector).collect())
        .collect();
    combination_feasible_with_off_set(&vectors, baselines, off_set)
}

fn random_seed() -> u64 {
    rng().random()
}

/// Half the machine's logical CPU count, at least one worker. This is the default
/// worker count used when a request does not specify one.
pub fn default_thread_count() -> usize {
    thread::available_parallelism()
        .map(|count| count.get() / 2)
        .unwrap_or(1)
        .clamp(1, MAX_THREAD_COUNT)
}

fn effective_thread_count(requested: Option<usize>, total_trials: usize) -> usize {
    requested
        .unwrap_or_else(default_thread_count)
        .clamp(1, MAX_THREAD_COUNT)
        .min(total_trials)
}

/// Splits `[0, total_trials)` into `thread_count` contiguous index ranges, with
/// the remainder spread over the first chunks so every chunk is non-empty when
/// possible.
fn trial_chunks(total_trials: usize, thread_count: usize) -> impl Iterator<Item = Range<usize>> {
    let base = total_trials / thread_count;
    let extra = total_trials % thread_count;
    (0..thread_count).map(move |worker| {
        let start = worker * base + worker.min(extra);
        let end = start + base + usize::from(worker < extra);
        start..end
    })
}
