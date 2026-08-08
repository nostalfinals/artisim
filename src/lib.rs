mod app;
mod catalog;
mod config;
mod constants;
mod simulation;

pub use app::{AppState, ResinApp, RunStatus, StartError};
pub use catalog::{
    ArtifactDomain, ArtifactSet, ArtifactSetId, Catalog, CatalogError, DomainId, bundled_catalog,
};
pub use config::{
    MainStat, Slot, SlotMainStats, TargetConfig, TrialRequest, ValidationError,
    validate_target_config,
};
pub use constants::{
    DEFAULT_TRIAL_COUNT, EXTRA_FIVE_STAR_TOTAL_WEIGHT, EXTRA_FIVE_STAR_WEIGHT, RESIN_PER_CLAIM,
    legal_main_stats, main_stat_weights,
};
pub use simulation::{
    AggregationError, ArtifactDrop, CancellationToken, CompletedStatistics, SimulationProgress,
    SimulationResult, aggregate_claims, derive_trial_seed, run_simulation, sample_domain_artifact,
    sample_domain_claim, simulate_trial,
};
