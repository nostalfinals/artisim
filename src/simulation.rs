use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use rand::{RngExt, SeedableRng, rng, rngs::StdRng};

use crate::catalog::{ArtifactDomain, ArtifactSetId, Catalog};
use crate::config::{
    MainStat, Slot, TargetConfig, TrialRequest, ValidationError, validate_target_config,
    validate_trial_request,
};
use crate::constants::{
    DOMAIN_SET_WEIGHTS, DOMAIN_SLOT_WEIGHTS, EXTRA_FIVE_STAR_TOTAL_WEIGHT, EXTRA_FIVE_STAR_WEIGHT,
    RESIN_PER_CLAIM, main_stat_weights,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArtifactDrop {
    pub set_id: ArtifactSetId,
    pub slot: Slot,
    pub main_stat: MainStat,
}

pub fn sample_domain_artifact<R>(rng: &mut R, domain: &ArtifactDomain) -> ArtifactDrop
where
    R: RngExt + ?Sized,
{
    let set_index = sample_weighted(rng, &DOMAIN_SET_WEIGHTS);
    let slot_index = sample_weighted(rng, &DOMAIN_SLOT_WEIGHTS);
    let slot = Slot::ALL[slot_index];
    let main_stat = sample_weighted(rng, main_stat_weights(slot));

    ArtifactDrop {
        set_id: domain.sets()[set_index].id().clone(),
        slot,
        main_stat,
    }
}

pub fn sample_domain_claim<R>(rng: &mut R, domain: &ArtifactDomain) -> Vec<ArtifactDrop>
where
    R: RngExt + ?Sized,
{
    let mut drops = Vec::with_capacity(2);
    drops.push(sample_domain_artifact(rng, domain));
    if rng.random_range(0..EXTRA_FIVE_STAR_TOTAL_WEIGHT) < EXTRA_FIVE_STAR_WEIGHT {
        drops.push(sample_domain_artifact(rng, domain));
    }
    drops
}

fn sample_weighted<R, T>(rng: &mut R, choices: &[(T, u32)]) -> T
where
    R: RngExt + ?Sized,
    T: Copy,
{
    assert!(!choices.is_empty(), "weighted choices must not be empty");
    if choices.len() == 1 {
        return choices[0].0;
    }
    let total_weight: u32 = choices.iter().map(|(_, weight)| *weight).sum();
    assert!(
        total_weight > 0,
        "weighted choices must have positive weight"
    );
    let mut ticket = rng.random_range(0..total_weight);
    for (value, weight) in choices {
        if ticket < *weight {
            return *value;
        }
        ticket -= *weight;
    }
    unreachable!("a weighted ticket must select an item")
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
    let mut claims = Vec::with_capacity(total_trials);
    let progress_interval = (total_trials / 100).max(1);

    report_progress(SimulationProgress::new(0, total_trials));
    for trial_index in 0..total_trials {
        if cancellation.is_cancelled() {
            return Ok(SimulationResult::Canceled {
                completed_trials: trial_index,
            });
        }

        let trial_seed = derive_trial_seed(base_seed, trial_index);
        let mut rng = StdRng::seed_from_u64(trial_seed);
        let trial_claims =
            match simulate_one_trial(&mut rng, domain, request.config(), cancellation) {
                Some(claims) => claims,
                None => {
                    return Ok(SimulationResult::Canceled {
                        completed_trials: trial_index,
                    });
                }
            };
        if cancellation.is_cancelled() {
            return Ok(SimulationResult::Canceled {
                completed_trials: trial_index,
            });
        }
        claims.push(trial_claims);

        let completed_trials = trial_index + 1;
        if completed_trials == total_trials || completed_trials % progress_interval == 0 {
            report_progress(SimulationProgress::new(completed_trials, total_trials));
        }
    }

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
    let mut filled = [false; Slot::COUNT];
    let mut claims = 0u64;

    loop {
        if cancellation.is_cancelled() {
            return None;
        }
        claims += 1;
        for artifact in sample_domain_claim(rng, domain) {
            if artifact.set_id == *config.target_set_id()
                && artifact.main_stat == config.main_stats().get(artifact.slot)
            {
                filled[artifact.slot.index()] = true;
            }
            if filled.iter().all(|filled| *filled) {
                return Some(claims);
            }
        }
    }
}

fn random_seed() -> u64 {
    rng().random()
}
