mod app;
mod catalog;
mod catalog_refresh;
mod config;
mod constants;
mod feasibility;
mod fonts;
mod persistence;
mod simulation;
mod substats;

pub use app::{
    AppState, CatalogRefreshStartError, CatalogRefreshState, MAX_TRIAL_COUNT, ResinApp, RunStatus,
    StartError,
};
pub use catalog::{
    ArtifactDomain, ArtifactSet, ArtifactSetId, Catalog, CatalogError, DomainId, bundled_catalog,
};
pub use catalog_refresh::{
    AppDataDirError, CachedCatalog, CatalogCache, CatalogCacheError, CatalogMetadata,
    CatalogOrigin, CatalogRefreshConfig, CatalogRefreshError, CatalogRefresher, CatalogResource,
    DEFAULT_CATALOG_API_BASE_URL, LoadedCatalog, application_data_dir, load_catalog_or_bundled,
    load_default_catalog, normalize_remote_catalog, parse_remote_catalog,
};
pub use config::{
    MainStat, OffSetArtifact, OffSetSubstat, OffsetArtifact, OffsetSubstat, Slot, SlotMainStats,
    TargetConfig, TrialRequest, ValidationError, validate_target_config,
};
pub use constants::{
    ARTIFACT_FOUR_LINE_WEIGHT, ARTIFACT_LINE_TOTAL_WEIGHT, ARTIFACT_THREE_LINE_WEIGHT,
    DEFAULT_TRIAL_COUNT, EXTRA_FIVE_STAR_TOTAL_WEIGHT, EXTRA_FIVE_STAR_WEIGHT, MAX_THREAD_COUNT,
    RESIN_PER_CLAIM, STRONGBOX_ARTIFACT_FOUR_LINE_WEIGHT, STRONGBOX_ARTIFACT_THREE_LINE_WEIGHT,
    SUBSTAT_ROLL_TIER_TOTAL_WEIGHT, SUBSTAT_TYPE_WEIGHTS, legal_main_stats, main_stat_weights,
};
pub use feasibility::{
    FeasibilityReport, attainable_roll_vectors, check_reachability, combination_feasible,
    combination_feasible_with_off_set, combination_feasible_with_offset,
};
pub use fonts::install_chinese_font;
pub use persistence::{
    AppConfigError, AppConfigStore, CONFIG_FILE_NAME, ConfigurationStore, PersistedConfiguration,
};
pub use simulation::{
    AggregationError, ArtifactDrop, ArtifactError, CancellationToken, CompletedStatistics,
    EnhancedArtifact, SimulationProgress, SimulationResult, StrongboxMaterialPool, SubstatRoll,
    aggregate_claims, candidate_threshold, default_thread_count, derive_trial_seed,
    enhance_artifact, run_simulation, sample_domain_artifact, sample_domain_claim,
    sample_roll_tier, sample_strongbox_artifact, sample_substat_types, simulate_trial,
};
pub use substats::{
    Rational, RationalParseError, RollTier, Substat, SubstatBaselines, SubstatRollVector,
};
