use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use eframe::egui;

use crate::catalog::{ArtifactSetId, Catalog, DomainId};
use crate::catalog_refresh::{
    CatalogCache, CatalogMetadata, CatalogOrigin, CatalogRefreshConfig, CatalogRefreshError,
    CatalogRefresher,
};
use crate::config::validate_target_config;
use crate::config::{
    MainStat, OffSetArtifact, Slot, SlotMainStats, TargetConfig, TrialRequest, ValidationError,
};
use crate::constants::{DEFAULT_TRIAL_COUNT, MAX_THREAD_COUNT, legal_main_stats};
use crate::feasibility::check_reachability;
use crate::persistence::{AppConfigError, AppConfigStore, PersistedConfiguration};
use crate::simulation::{
    CancellationToken, CompletedStatistics, SimulationProgress, SimulationResult,
    default_thread_count, run_simulation,
};
use crate::substats::{Rational, Substat, SubstatBaselines};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RunStatus {
    Ready,
    Running,
    Completed,
    Canceled,
}

pub const MAX_TRIAL_COUNT: usize = 100_000_000;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StartError {
    AlreadyRunning,
    InvalidTrialCount,
    TrialCountOutOfRange { maximum: usize },
    InvalidSeed,
    InvalidThreadCount,
    ThreadCountOutOfRange { maximum: usize },
    Validation(Vec<ValidationError>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CatalogRefreshStartError {
    AlreadyRunning,
    InvalidConfiguration(String),
    ApplicationDataDirectory(String),
}

struct RunningSimulation {
    job_id: u64,
    configuration_revision: u64,
    cancellation: CancellationToken,
    receiver: mpsc::Receiver<WorkerMessage>,
    _worker: JoinHandle<()>,
}

enum WorkerMessage {
    Progress {
        job_id: u64,
        progress: SimulationProgress,
    },
    Finished {
        job_id: u64,
        result: Result<SimulationResult, Vec<ValidationError>>,
    },
}

struct RunningCatalogRefresh {
    receiver: mpsc::Receiver<Result<(Catalog, u64), CatalogRefreshError>>,
    _worker: JoinHandle<()>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CatalogRefreshState {
    Idle,
    Running,
    Succeeded,
    Failed,
}

pub struct AppState {
    catalog: Arc<Catalog>,
    catalog_metadata: CatalogMetadata,
    config_store: Option<AppConfigStore>,
    persistence_error: Option<String>,
    configuration_revision: u64,
    next_job_id: u64,
    last_result_job_id: Option<u64>,
    catalog_refresh_state: CatalogRefreshState,
    catalog_refresh_error: Option<String>,
    catalog_refresh: Option<RunningCatalogRefresh>,
    domain_id: DomainId,
    target_set_id: ArtifactSetId,
    main_stats: SlotMainStats,
    substat_selected: [bool; Substat::COUNT],
    substat_inputs: [String; Substat::COUNT],
    off_set_enabled: bool,
    strongbox_enabled: bool,
    off_set_slot: Slot,
    off_set_main_stat: MainStat,
    off_set_substats: [Substat; 4],
    off_set_value_inputs: [String; 4],
    warnings: Vec<Substat>,
    trial_count_input: String,
    seed_input: String,
    thread_count_input: String,
    status: RunStatus,
    progress: Option<SimulationProgress>,
    last_result: Option<CompletedStatistics>,
    validation_errors: Vec<ValidationError>,
    start_error: Option<StartError>,
    running: Option<RunningSimulation>,
}

impl AppState {
    pub fn new(catalog: Catalog) -> Self {
        Self::new_with_catalog_metadata(catalog, CatalogMetadata::bundled())
    }

    pub fn new_with_catalog_metadata(catalog: Catalog, metadata: CatalogMetadata) -> Self {
        Self::new_internal(catalog, metadata, None)
    }

    pub fn new_with_store(catalog: Catalog, store: Option<AppConfigStore>) -> Self {
        Self::new_internal(catalog, CatalogMetadata::bundled(), store)
    }

    pub fn new_with_catalog_metadata_and_store(
        catalog: Catalog,
        metadata: CatalogMetadata,
        store: Option<AppConfigStore>,
    ) -> Self {
        Self::new_internal(catalog, metadata, store)
    }

    fn new_internal(
        catalog: Catalog,
        metadata: CatalogMetadata,
        config_store: Option<AppConfigStore>,
    ) -> Self {
        let (domain_id, target_set_id) = {
            let domain = catalog
                .domains()
                .first()
                .expect("an application catalog must contain a domain");
            (domain.id().clone(), domain.sets()[0].id().clone())
        };
        let mut state = Self {
            catalog: Arc::new(catalog),
            catalog_metadata: metadata,
            config_store,
            persistence_error: None,
            configuration_revision: 0,
            next_job_id: 0,
            last_result_job_id: None,
            catalog_refresh_state: CatalogRefreshState::Idle,
            catalog_refresh_error: None,
            catalog_refresh: None,
            domain_id,
            target_set_id,
            main_stats: SlotMainStats::default(),
            substat_selected: [false; Substat::COUNT],
            substat_inputs: std::array::from_fn(|_| "1.0".to_string()),
            off_set_enabled: false,
            strongbox_enabled: false,
            off_set_slot: Slot::Flower,
            off_set_main_stat: MainStat::FlatHp,
            off_set_substats: [
                Substat::FlatAtk,
                Substat::FlatDef,
                Substat::HpPercent,
                Substat::AtkPercent,
            ],
            off_set_value_inputs: std::array::from_fn(|_| "0".to_string()),
            warnings: Vec::new(),
            trial_count_input: DEFAULT_TRIAL_COUNT.to_string(),
            seed_input: String::new(),
            thread_count_input: default_thread_count().to_string(),
            status: RunStatus::Ready,
            progress: None,
            last_result: None,
            validation_errors: Vec::new(),
            start_error: None,
            running: None,
        };

        if let Some(store) = state.config_store.clone() {
            match store.load() {
                Ok(configuration) => {
                    if !state.restore_configuration(configuration) {
                        state.persistence_error = Some(
                            "已保存的配置与当前目录或概率规则不兼容，已恢复默认配置".to_string(),
                        );
                    }
                }
                Err(AppConfigError::Missing) => {}
                Err(error) => state.persistence_error = Some(error.to_string()),
            }
        }
        state
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    pub const fn catalog_metadata(&self) -> CatalogMetadata {
        self.catalog_metadata
    }

    pub const fn catalog_origin(&self) -> CatalogOrigin {
        self.catalog_metadata.origin()
    }

    pub const fn catalog_updated_at(&self) -> Option<u64> {
        self.catalog_metadata.updated_at()
    }

    pub const fn catalog_refresh_state(&self) -> CatalogRefreshState {
        self.catalog_refresh_state
    }

    pub fn catalog_refresh_error(&self) -> Option<&str> {
        self.catalog_refresh_error.as_deref()
    }

    pub fn is_catalog_refreshing(&self) -> bool {
        self.catalog_refresh.is_some()
    }

    pub fn persistence_error(&self) -> Option<&str> {
        self.persistence_error.as_deref()
    }

    pub const fn configuration_revision(&self) -> u64 {
        self.configuration_revision
    }

    pub fn active_job_id(&self) -> Option<u64> {
        self.running.as_ref().map(|running| running.job_id)
    }

    pub fn last_result_job_id(&self) -> Option<u64> {
        self.last_result_job_id
    }

    pub fn running_configuration_is_current(&self) -> bool {
        self.running
            .as_ref()
            .is_none_or(|running| running.configuration_revision == self.configuration_revision)
    }

    pub fn persisted_configuration(&self) -> PersistedConfiguration {
        PersistedConfiguration::new(
            self.domain_id.clone(),
            self.target_set_id.clone(),
            self.main_stats,
            self.substat_selected,
            self.substat_inputs.clone(),
            self.off_set_enabled,
            self.strongbox_enabled,
            self.off_set_slot,
            self.off_set_main_stat,
            self.off_set_substats,
            self.off_set_value_inputs.clone(),
            self.trial_count_input.clone(),
            self.seed_input.clone(),
            self.thread_count_input.clone(),
        )
    }

    pub fn selected_domain_id(&self) -> &DomainId {
        &self.domain_id
    }

    pub fn selected_set_id(&self) -> &ArtifactSetId {
        &self.target_set_id
    }

    pub fn main_stats(&self) -> SlotMainStats {
        self.main_stats
    }

    pub fn off_set_enabled(&self) -> bool {
        self.off_set_enabled
    }

    pub fn strongbox_enabled(&self) -> bool {
        self.strongbox_enabled
    }

    pub fn set_strongbox_enabled(&mut self, enabled: bool) {
        if self.strongbox_enabled != enabled {
            self.strongbox_enabled = enabled;
            self.configuration_changed();
        }
    }

    pub fn set_off_set_enabled(&mut self, enabled: bool) {
        if self.off_set_enabled != enabled {
            self.off_set_enabled = enabled;
            self.configuration_changed();
        }
    }

    pub fn off_set_slot(&self) -> Slot {
        self.off_set_slot
    }

    pub fn set_off_set_slot(&mut self, slot: Slot) {
        let mut changed = self.off_set_slot != slot;
        if self.off_set_slot != slot {
            self.off_set_slot = slot;
        }
        if !legal_main_stats(slot).contains(&self.off_set_main_stat) {
            self.off_set_main_stat = legal_main_stats(slot)[0];
            changed = true;
        }
        if changed {
            self.configuration_changed();
        }
    }

    pub fn off_set_main_stat(&self) -> MainStat {
        self.off_set_main_stat
    }

    pub fn set_off_set_main_stat(&mut self, main_stat: MainStat) {
        if legal_main_stats(self.off_set_slot).contains(&main_stat)
            && self.off_set_main_stat != main_stat
        {
            self.off_set_main_stat = main_stat;
            self.configuration_changed();
        }
    }

    pub fn off_set_substat(&self, index: usize) -> Substat {
        self.off_set_substats[index]
    }

    pub fn set_off_set_substat(&mut self, index: usize, stat: Substat) {
        if self.off_set_substats[index] != stat {
            self.off_set_substats[index] = stat;
            self.configuration_changed();
        }
    }

    pub fn off_set_value_input(&self, index: usize) -> &str {
        &self.off_set_value_inputs[index]
    }

    pub fn set_off_set_value_input(&mut self, index: usize, value: impl Into<String>) {
        let value = value.into();
        if self.off_set_value_inputs[index] != value {
            self.off_set_value_inputs[index] = value;
            self.configuration_changed();
        }
    }

    pub fn trial_count_input(&self) -> &str {
        &self.trial_count_input
    }

    pub fn seed_input(&self) -> &str {
        &self.seed_input
    }

    pub fn thread_count_input(&self) -> &str {
        &self.thread_count_input
    }

    pub fn set_trial_count_input(&mut self, value: impl Into<String>) {
        let value = value.into();
        if self.trial_count_input != value {
            self.trial_count_input = value;
            self.configuration_changed();
        }
    }

    pub fn set_seed_input(&mut self, value: impl Into<String>) {
        let value = value.into();
        if self.seed_input != value {
            self.seed_input = value;
            self.configuration_changed();
        }
    }

    pub fn set_thread_count_input(&mut self, value: impl Into<String>) {
        let value = value.into();
        if self.thread_count_input != value {
            self.thread_count_input = value;
            self.configuration_changed();
        }
    }

    pub fn set_domain(&mut self, domain_id: DomainId) {
        if let Some(domain) = self.catalog.domain(&domain_id)
            && self.domain_id != domain_id
        {
            self.domain_id = domain_id;
            self.target_set_id = domain.sets()[0].id().clone();
            self.configuration_changed();
        }
    }

    pub fn set_target_set(&mut self, target_set_id: ArtifactSetId) {
        if self
            .catalog
            .domain(&self.domain_id)
            .is_some_and(|domain| domain.sets().iter().any(|set| set.id() == &target_set_id))
            && self.target_set_id != target_set_id
        {
            self.target_set_id = target_set_id;
            self.configuration_changed();
        }
    }

    pub fn set_main_stat(&mut self, slot: Slot, main_stat: MainStat) {
        if legal_main_stats(slot).contains(&main_stat) && self.main_stats.get(slot) != main_stat {
            self.main_stats[slot] = main_stat;
            self.configuration_changed();
        }
    }

    pub fn is_substat_selected(&self, stat: Substat) -> bool {
        self.substat_selected[stat.index()]
    }

    pub fn set_substat_selected(&mut self, stat: Substat, selected: bool) {
        if self.substat_selected[stat.index()] != selected {
            self.substat_selected[stat.index()] = selected;
            self.configuration_changed();
        }
    }

    pub fn substat_baseline_input(&self, stat: Substat) -> &str {
        &self.substat_inputs[stat.index()]
    }

    pub fn set_substat_baseline_input(&mut self, stat: Substat, value: impl Into<String>) {
        let value = value.into();
        if self.substat_inputs[stat.index()] != value {
            self.substat_inputs[stat.index()] = value;
            self.configuration_changed();
        }
    }

    pub fn substat_baselines(&self) -> SubstatBaselines {
        let mut baselines = SubstatBaselines::empty();
        for stat in Substat::ALL {
            if self.is_substat_selected(stat)
                && let Ok(value) = Rational::from_decimal_str(self.substat_baseline_input(stat))
                && value.is_positive()
            {
                baselines.set(stat, value);
            }
        }
        baselines
    }

    pub fn warnings(&self) -> &[Substat] {
        &self.warnings
    }

    pub fn validation_errors(&self) -> &[ValidationError] {
        &self.validation_errors
    }

    pub fn start_error(&self) -> Option<&StartError> {
        self.start_error.as_ref()
    }

    pub fn status(&self) -> RunStatus {
        self.status
    }

    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    pub fn progress(&self) -> Option<SimulationProgress> {
        self.progress
    }

    pub fn last_result(&self) -> Option<&CompletedStatistics> {
        self.last_result.as_ref()
    }

    fn configuration_changed(&mut self) {
        self.configuration_revision = self.configuration_revision.wrapping_add(1);
        self.validation_errors.clear();
        self.start_error = None;
        self.warnings.clear();
        self.last_result = None;
        self.last_result_job_id = None;
        self.persistence_error = None;
        if self.running.is_none() {
            self.status = RunStatus::Ready;
            self.progress = None;
        }
        self.persist_configuration_if_valid();
    }

    fn parse_trial_count(&self) -> Result<usize, StartError> {
        match self.trial_count_input.trim().parse::<u64>() {
            Ok(count) if count > 0 && count <= MAX_TRIAL_COUNT as u64 => Ok(count as usize),
            Ok(0) => Err(StartError::InvalidTrialCount),
            Ok(_) => Err(StartError::TrialCountOutOfRange {
                maximum: MAX_TRIAL_COUNT,
            }),
            Err(_) => Err(StartError::InvalidTrialCount),
        }
    }

    fn parse_seed(&self) -> Result<Option<u64>, StartError> {
        if self.seed_input.trim().is_empty() {
            Ok(None)
        } else {
            self.seed_input
                .trim()
                .parse::<u64>()
                .map(Some)
                .map_err(|_| StartError::InvalidSeed)
        }
    }

    fn parse_thread_count(&self) -> Result<Option<usize>, StartError> {
        let input = self.thread_count_input.trim();
        if input.is_empty() {
            // An empty input keeps the machine-derived default (half the logical
            // CPU count).
            return Ok(None);
        }
        match input.parse::<u64>() {
            Ok(count) if count > 0 && count <= MAX_THREAD_COUNT as u64 => Ok(Some(count as usize)),
            Ok(0) => Err(StartError::InvalidThreadCount),
            Ok(_) => Err(StartError::ThreadCountOutOfRange {
                maximum: MAX_THREAD_COUNT,
            }),
            Err(_) => Err(StartError::InvalidThreadCount),
        }
    }

    fn build_target_config(
        &self,
        substat_baselines: SubstatBaselines,
        off_set: Option<OffSetArtifact>,
    ) -> TargetConfig {
        TargetConfig::with_off_set(
            self.domain_id.clone(),
            self.target_set_id.clone(),
            self.main_stats,
            substat_baselines,
            off_set,
        )
        .with_strongbox_enabled(self.strongbox_enabled)
    }

    fn current_valid_target_config(&self) -> Result<TargetConfig, Vec<ValidationError>> {
        let substat_baselines = self.parse_substat_baselines()?;
        let off_set = self.parse_off_set()?;
        let config = self.build_target_config(substat_baselines, off_set);
        validate_target_config(&self.catalog, &config).map(|()| config)
    }

    fn persist_configuration_if_valid(&mut self) {
        let Some(store) = self.config_store.clone() else {
            return;
        };
        if self.parse_trial_count().is_err()
            || self.parse_seed().is_err()
            || self.parse_thread_count().is_err()
        {
            return;
        }
        if self.current_valid_target_config().is_err() {
            return;
        }
        match store.save(&self.persisted_configuration()) {
            Ok(()) => self.persistence_error = None,
            Err(error) => self.persistence_error = Some(error.to_string()),
        }
    }

    fn apply_persisted_configuration(&mut self, configuration: &PersistedConfiguration) {
        self.domain_id = configuration.domain_id().clone();
        self.target_set_id = configuration.target_set_id().clone();
        self.main_stats = configuration.main_stats();
        self.substat_selected = configuration.substat_selected();
        self.substat_inputs = configuration.substat_inputs().clone();
        self.off_set_enabled = configuration.off_set_enabled();
        self.strongbox_enabled = configuration.strongbox_enabled();
        self.off_set_slot = configuration.off_set_slot();
        self.off_set_main_stat = configuration.off_set_main_stat();
        self.off_set_substats = configuration.off_set_substats();
        self.off_set_value_inputs = configuration.off_set_value_inputs().clone();
        self.trial_count_input = configuration.trial_count_input().to_string();
        self.seed_input = configuration.seed_input().to_string();
        self.thread_count_input = configuration.thread_count_input().to_string();
    }

    fn restore_configuration(&mut self, configuration: PersistedConfiguration) -> bool {
        let previous = self.persisted_configuration();
        let domain_id = configuration.domain_id().clone();
        let Some(domain) = self.catalog.domain(&domain_id) else {
            return false;
        };
        if !domain
            .sets()
            .iter()
            .any(|set| set.id() == configuration.target_set_id())
            || Slot::ALL
                .into_iter()
                .any(|slot| !legal_main_stats(slot).contains(&configuration.main_stats().get(slot)))
        {
            return false;
        }
        if configuration
            .trial_count_input()
            .trim()
            .parse::<u64>()
            .ok()
            .is_none_or(|count| count == 0 || count > MAX_TRIAL_COUNT as u64)
            || (!configuration.seed_input().trim().is_empty()
                && configuration.seed_input().trim().parse::<u64>().is_err())
            || invalid_thread_count_input(configuration.thread_count_input())
        {
            return false;
        }

        self.apply_persisted_configuration(&configuration);

        let Ok(target_config) = self.current_valid_target_config() else {
            self.apply_persisted_configuration(&previous);
            return false;
        };
        self.warnings = substat_warnings(&target_config);
        true
    }

    fn parse_substat_baselines(&self) -> Result<SubstatBaselines, Vec<ValidationError>> {
        let mut baselines = SubstatBaselines::empty();
        let mut errors = Vec::new();
        for stat in Substat::ALL {
            if !self.is_substat_selected(stat) {
                continue;
            }
            match Rational::from_decimal_str(self.substat_baseline_input(stat)) {
                Ok(value) => baselines.set(stat, value),
                Err(_) => errors.push(ValidationError::InvalidSubstatBaselineInput {
                    stat,
                    input: self.substat_baseline_input(stat).to_string(),
                }),
            }
        }
        errors.is_empty().then_some(baselines).ok_or(errors)
    }

    fn parse_off_set(&self) -> Result<Option<OffSetArtifact>, Vec<ValidationError>> {
        if !self.off_set_enabled {
            return Ok(None);
        }

        let mut parsed = Vec::with_capacity(4);
        let mut errors = Vec::new();
        for index in 0..4 {
            let stat = self.off_set_substats[index];
            match Rational::from_decimal_str(&self.off_set_value_inputs[index]) {
                Ok(value) => parsed.push((stat, value)),
                Err(_) => errors.push(ValidationError::InvalidOffSetSubstatInput {
                    index,
                    stat,
                    input: self.off_set_value_inputs[index].clone(),
                }),
            }
        }
        if errors.is_empty() {
            Ok(Some(OffSetArtifact::new(
                self.off_set_slot,
                self.off_set_main_stat,
                parsed,
            )))
        } else {
            Err(errors)
        }
    }

    pub fn start_catalog_refresh(&mut self) -> Result<(), CatalogRefreshStartError> {
        let cache = CatalogCache::for_current_user().map_err(|error| {
            CatalogRefreshStartError::ApplicationDataDirectory(error.to_string())
        })?;
        self.start_catalog_refresh_with(CatalogRefreshConfig::default(), cache)
    }

    pub fn start_catalog_refresh_with(
        &mut self,
        config: CatalogRefreshConfig,
        cache: CatalogCache,
    ) -> Result<(), CatalogRefreshStartError> {
        if self.is_catalog_refreshing() {
            return Err(CatalogRefreshStartError::AlreadyRunning);
        }
        let refresher = CatalogRefresher::new(config)
            .map_err(|error| CatalogRefreshStartError::InvalidConfiguration(error.to_string()))?;
        let (sender, receiver) = mpsc::channel();
        let worker = thread::spawn(move || {
            let result = refresher.refresh().and_then(|catalog| {
                let updated_at = cache.save(&catalog).map_err(CatalogRefreshError::from)?;
                Ok((catalog, updated_at))
            });
            let _ = sender.send(result);
        });
        self.catalog_refresh_state = CatalogRefreshState::Running;
        self.catalog_refresh_error = None;
        self.catalog_refresh = Some(RunningCatalogRefresh {
            receiver,
            _worker: worker,
        });
        Ok(())
    }

    fn poll_catalog_refresh(&mut self) {
        let mut finished = None;
        if let Some(refresh) = &self.catalog_refresh {
            while let Ok(result) = refresh.receiver.try_recv() {
                finished = Some(result);
            }
        }

        if let Some(result) = finished {
            self.catalog_refresh.take();
            match result {
                Ok((catalog, updated_at)) => {
                    self.replace_catalog(catalog);
                    self.catalog_metadata = CatalogMetadata::online(updated_at);
                    self.catalog_refresh_state = CatalogRefreshState::Succeeded;
                    self.catalog_refresh_error = None;
                }
                Err(error) => {
                    self.catalog_refresh_state = CatalogRefreshState::Failed;
                    self.catalog_refresh_error = Some(error.to_string());
                }
            }
        }
    }

    fn replace_catalog(&mut self, catalog: Catalog) {
        let next_domain_id = self
            .catalog
            .domain(&self.domain_id)
            .filter(|_| catalog.domain(&self.domain_id).is_some())
            .map(|_| self.domain_id.clone())
            .or_else(|| catalog.domains().first().map(|domain| domain.id().clone()))
            .expect("a replacement catalog must contain a domain");
        let next_set_id = catalog
            .domain(&next_domain_id)
            .and_then(|domain| {
                domain
                    .sets()
                    .iter()
                    .find(|set| set.id() == &self.target_set_id)
                    .map(|set| set.id().clone())
            })
            .or_else(|| {
                catalog
                    .domain(&next_domain_id)
                    .map(|domain| domain.sets()[0].id().clone())
            })
            .expect("a replacement catalog domain must contain two sets");
        self.catalog = Arc::new(catalog);
        self.domain_id = next_domain_id;
        self.target_set_id = next_set_id;
        self.configuration_changed();
    }

    pub fn start_simulation(&mut self) -> Result<(), StartError> {
        if self.is_running() {
            let error = StartError::AlreadyRunning;
            self.start_error = Some(error.clone());
            return Err(error);
        }

        let trial_count = match self.parse_trial_count() {
            Ok(count) => count,
            Err(error) => {
                self.start_error = Some(error.clone());
                return Err(error);
            }
        };
        let seed = match self.parse_seed() {
            Ok(seed) => seed,
            Err(error) => {
                self.start_error = Some(error.clone());
                return Err(error);
            }
        };
        let thread_count = match self.parse_thread_count() {
            Ok(thread_count) => thread_count,
            Err(error) => {
                self.start_error = Some(error.clone());
                return Err(error);
            }
        };

        let substat_baselines = match self.parse_substat_baselines() {
            Ok(baselines) => baselines,
            Err(errors) => {
                self.validation_errors = errors.clone();
                let error = StartError::Validation(errors);
                self.start_error = Some(error.clone());
                return Err(error);
            }
        };
        let off_set = match self.parse_off_set() {
            Ok(off_set) => off_set,
            Err(errors) => {
                self.validation_errors = errors.clone();
                let error = StartError::Validation(errors);
                self.start_error = Some(error.clone());
                return Err(error);
            }
        };
        let config = self.build_target_config(substat_baselines, off_set);
        if let Err(errors) = validate_target_config(&self.catalog, &config) {
            self.validation_errors = errors.clone();
            let error = StartError::Validation(errors);
            self.start_error = Some(error.clone());
            return Err(error);
        }

        self.warnings = substat_warnings(&config);
        self.persist_configuration_if_valid();
        let mut request = TrialRequest::new(config, trial_count, seed);
        if let Some(thread_count) = thread_count {
            request = request.with_thread_count(thread_count);
        }
        let cancellation = CancellationToken::new();
        let worker_cancellation = cancellation.clone();
        let catalog = Arc::clone(&self.catalog);
        self.next_job_id = self.next_job_id.wrapping_add(1);
        let job_id = self.next_job_id;
        let (sender, receiver) = mpsc::channel();
        let worker = thread::spawn(move || {
            let result = run_simulation(request, &catalog, &worker_cancellation, |progress| {
                let _ = sender.send(WorkerMessage::Progress { job_id, progress });
            });
            let _ = sender.send(WorkerMessage::Finished { job_id, result });
        });

        // A new job owns a new progress stream and result. Never display a prior
        // job's report while this job is running or after it is canceled.
        self.last_result = None;
        self.last_result_job_id = None;
        self.validation_errors.clear();
        self.start_error = None;
        self.status = RunStatus::Running;
        self.progress = Some(SimulationProgress::new(0, trial_count));
        self.running = Some(RunningSimulation {
            job_id,
            configuration_revision: self.configuration_revision,
            cancellation,
            receiver,
            _worker: worker,
        });
        Ok(())
    }

    pub fn cancel_simulation(&mut self) {
        if let Some(running) = &self.running {
            running.cancellation.cancel();
        }
    }

    pub fn poll(&mut self) {
        self.poll_catalog_refresh();
        let Some((job_id, configuration_revision)) = self
            .running
            .as_ref()
            .map(|running| (running.job_id, running.configuration_revision))
        else {
            return;
        };

        let mut finished = None;
        if let Some(running) = &self.running {
            while let Ok(message) = running.receiver.try_recv() {
                match message {
                    WorkerMessage::Progress {
                        job_id: message_job_id,
                        progress,
                    } if message_job_id == job_id => self.progress = Some(progress),
                    WorkerMessage::Finished {
                        job_id: message_job_id,
                        result,
                    } if message_job_id == job_id => finished = Some(result),
                    WorkerMessage::Progress { .. } | WorkerMessage::Finished { .. } => {}
                }
            }
        }

        let Some(result) = finished else {
            return;
        };
        let cancellation_requested = self
            .running
            .as_ref()
            .is_some_and(|running| running.cancellation.is_cancelled());
        self.running.take();
        let current_configuration = configuration_revision == self.configuration_revision;
        match result {
            Ok(SimulationResult::Completed(statistics))
                if current_configuration && !cancellation_requested =>
            {
                self.progress = Some(SimulationProgress::new(
                    statistics.completed_trials(),
                    statistics.completed_trials(),
                ));
                self.last_result_job_id = Some(job_id);
                self.last_result = Some(statistics);
                self.status = RunStatus::Completed;
            }
            Ok(SimulationResult::Canceled { completed_trials }) if current_configuration => {
                if let Some(progress) = self.progress {
                    self.progress = Some(SimulationProgress::new(
                        completed_trials,
                        progress.total_trials(),
                    ));
                }
                self.status = RunStatus::Canceled;
            }
            Err(errors) if current_configuration => {
                self.validation_errors = errors.clone();
                self.start_error = Some(StartError::Validation(errors));
                self.status = RunStatus::Ready;
                self.progress = None;
            }
            // The form or catalog changed while the immutable worker snapshot was
            // running, or cancellation was requested after the worker finished but
            // before the UI consumed its message. Its report is deliberately
            // discarded rather than being attributed to the newer configuration.
            Ok(SimulationResult::Completed(_))
                if current_configuration && cancellation_requested =>
            {
                self.status = RunStatus::Canceled;
                self.progress = None;
            }
            Ok(SimulationResult::Completed(_)) | Ok(SimulationResult::Canceled { .. }) | Err(_) => {
                self.status = RunStatus::Ready;
                self.progress = None;
            }
        }
    }
}

impl Drop for AppState {
    fn drop(&mut self) {
        if let Some(running) = &self.running {
            running.cancellation.cancel();
        }
        self.persist_configuration_if_valid();
    }
}

fn invalid_thread_count_input(input: &str) -> bool {
    let input = input.trim();
    !input.is_empty()
        && !input
            .parse::<u64>()
            .is_ok_and(|count| count > 0 && count <= MAX_THREAD_COUNT as u64)
}

fn substat_warnings(config: &TargetConfig) -> Vec<Substat> {
    let report = check_reachability(config);
    if !report.is_reachable() {
        return Vec::new();
    }
    config
        .substat_baselines()
        .iter()
        .filter_map(|(stat, baseline)| {
            (baseline > report.maximum_for(stat) * Rational::new(4, 5)).then_some(stat)
        })
        .collect()
}

pub struct ResinApp {
    state: AppState,
}

impl ResinApp {
    pub fn new(catalog: Catalog) -> Self {
        Self {
            state: AppState::new(catalog),
        }
    }

    pub fn new_with_catalog_metadata(catalog: Catalog, metadata: CatalogMetadata) -> Self {
        Self {
            state: AppState::new_with_catalog_metadata(catalog, metadata),
        }
    }

    pub fn new_with_catalog_metadata_and_store(
        catalog: Catalog,
        metadata: CatalogMetadata,
        store: Option<AppConfigStore>,
    ) -> Self {
        Self {
            state: AppState::new_with_catalog_metadata_and_store(catalog, metadata, store),
        }
    }

    pub fn start_catalog_refresh(&mut self) -> Result<(), CatalogRefreshStartError> {
        self.state.start_catalog_refresh()
    }

    pub fn state(&self) -> &AppState {
        &self.state
    }
}

impl eframe::App for ResinApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.state.poll();
        ui.ctx().set_visuals(egui::Visuals::dark());

        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("圣遗物树脂模拟器");
            ui.label("完整配置、可复现模拟与安全的目录/配置回退");
            ui.separator();
            ui.columns(2, |columns| {
                egui::ScrollArea::vertical()
                    .id_salt("configuration-scroll")
                    .show(&mut columns[0], |ui| {
                        draw_configuration(ui, &mut self.state);
                    });
                egui::ScrollArea::vertical().id_salt("results-scroll").show(
                    &mut columns[1],
                    |ui| {
                        draw_results(ui, &mut self.state);
                    },
                );
            });
        });

        if self.state.is_running() || self.state.is_catalog_refreshing() {
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }
    }
}

fn catalog_origin_text(metadata: CatalogMetadata) -> String {
    match metadata.origin() {
        CatalogOrigin::Bundled => "目录：内置快照".to_string(),
        CatalogOrigin::Cached => format!(
            "目录：本地缓存（更新时间 {}）",
            metadata.updated_at().unwrap_or_default()
        ),
        CatalogOrigin::Online => format!(
            "目录：在线更新（更新时间 {}）",
            metadata.updated_at().unwrap_or_default()
        ),
    }
}

fn draw_configuration(ui: &mut egui::Ui, state: &mut AppState) {
    ui.heading("目标配置");
    ui.horizontal(|ui| {
        ui.label(catalog_origin_text(state.catalog_metadata()));
        if ui
            .add_enabled(
                !state.is_catalog_refreshing(),
                egui::Button::new("刷新在线目录"),
            )
            .clicked()
        {
            let _ = state.start_catalog_refresh();
        }
    });
    match state.catalog_refresh_state() {
        CatalogRefreshState::Running => ui.label("目录刷新中"),
        CatalogRefreshState::Succeeded => ui.label("目录刷新成功"),
        CatalogRefreshState::Failed => {
            ui.colored_label(egui::Color32::YELLOW, "目录刷新失败，继续使用当前目录")
        }
        CatalogRefreshState::Idle => ui.label(""),
    };
    if let Some(error) = state.persistence_error() {
        ui.colored_label(egui::Color32::YELLOW, format!("配置存储提示：{error}"));
    }
    ui.label("目录只提供名称和套装关系；概率规则始终使用内置模型。");

    ui.separator();
    ui.heading("秘境与目标套装");
    let domains = state.catalog().domains().to_vec();
    let mut selected_domain = state.selected_domain_id().clone();
    egui::ComboBox::from_label("秘境")
        .selected_text(
            domains
                .iter()
                .find(|domain| domain.id() == &selected_domain)
                .map_or("", |domain| domain.name_zh()),
        )
        .show_ui(ui, |ui| {
            for domain in &domains {
                ui.selectable_value(&mut selected_domain, domain.id().clone(), domain.name_zh());
            }
        });
    if selected_domain != *state.selected_domain_id() {
        state.set_domain(selected_domain);
    }

    let domain = state
        .catalog()
        .domain(state.selected_domain_id())
        .expect("selected domain must be in the catalog");
    let mut selected_set = state.selected_set_id().clone();
    egui::ComboBox::from_label("目标套装")
        .selected_text(
            domain
                .sets()
                .iter()
                .find(|set| set.id() == &selected_set)
                .map_or("", |set| set.name_zh()),
        )
        .show_ui(ui, |ui| {
            for set in domain.sets() {
                ui.selectable_value(&mut selected_set, set.id().clone(), set.name_zh());
            }
        });
    if selected_set != *state.selected_set_id() {
        state.set_target_set(selected_set);
    }

    ui.separator();
    ui.label("五个部位的主属性");
    for slot in Slot::ALL {
        let mut selected_stat = state.main_stats().get(slot);
        egui::ComboBox::from_label(slot.name_zh())
            .selected_text(selected_stat.name_zh())
            .show_ui(ui, |ui| {
                for stat in legal_main_stats(slot) {
                    ui.selectable_value(&mut selected_stat, *stat, stat.name_zh());
                }
            });
        if selected_stat != state.main_stats().get(slot) {
            state.set_main_stat(slot, selected_stat);
        }
    }

    ui.separator();
    ui.label("已有散件（最多一件）");
    let mut off_set_enabled = state.off_set_enabled();
    if ui
        .checkbox(&mut off_set_enabled, "启用散件并排除对应部位")
        .changed()
    {
        state.set_off_set_enabled(off_set_enabled);
    }
    if state.off_set_enabled() {
        ui.label(format!("已排除部位：{}", state.off_set_slot().name_zh()));

        let mut off_set_slot = state.off_set_slot();
        egui::ComboBox::from_label("散件部位")
            .selected_text(off_set_slot.name_zh())
            .show_ui(ui, |ui| {
                for slot in Slot::ALL {
                    ui.selectable_value(&mut off_set_slot, slot, slot.name_zh());
                }
            });
        if off_set_slot != state.off_set_slot() {
            state.set_off_set_slot(off_set_slot);
        }

        let mut off_set_main_stat = state.off_set_main_stat();
        egui::ComboBox::from_label("散件主属性")
            .selected_text(off_set_main_stat.name_zh())
            .show_ui(ui, |ui| {
                for stat in legal_main_stats(state.off_set_slot()) {
                    ui.selectable_value(&mut off_set_main_stat, *stat, stat.name_zh());
                }
            });
        if off_set_main_stat != state.off_set_main_stat() {
            state.set_off_set_main_stat(off_set_main_stat);
        }

        for index in 0..4 {
            let mut substat = state.off_set_substat(index);
            let mut value = state.off_set_value_input(index).to_string();
            let mut value_changed = false;
            ui.horizontal(|ui| {
                ui.label(format!("散件副属性 {}", index + 1));
                egui::ComboBox::from_id_salt(("off-set-substat", index))
                    .selected_text(substat.name_zh())
                    .show_ui(ui, |ui| {
                        for stat in Substat::ALL {
                            ui.selectable_value(&mut substat, stat, stat.name_zh());
                        }
                    });
                value_changed = ui
                    .add(
                        egui::TextEdit::singleline(&mut value)
                            .desired_width(88.0)
                            .hint_text("0"),
                    )
                    .changed();
                ui.label("实际数值");
            });
            if substat != state.off_set_substat(index) {
                state.set_off_set_substat(index, substat);
            }
            if value_changed {
                state.set_off_set_value_input(index, value);
            }
        }
    }

    ui.separator();
    let mut strongbox_enabled = state.strongbox_enabled();
    if ui
        .checkbox(
            &mut strongbox_enabled,
            "启用圣遗物 Strongbox（3 件换 1 件）",
        )
        .changed()
    {
        state.set_strongbox_enabled(strongbox_enabled);
    }
    if state.strongbox_enabled() {
        ui.label("未强化的五星会持续兑换目标套装，兑换不消耗树脂");
    }

    ui.separator();
    ui.heading("目标副属性");
    ui.label("只筛选勾选的属性；输入全套装备所需的平均滚数，可使用小数。");
    for stat in Substat::ALL {
        let mut selected = state.is_substat_selected(stat);
        let mut input = state.substat_baseline_input(stat).to_string();
        let mut input_changed = false;
        ui.horizontal(|ui| {
            if ui.checkbox(&mut selected, stat.name_zh()).changed() {
                state.set_substat_selected(stat, selected);
            }
            input_changed = ui
                .add_enabled(
                    selected,
                    egui::TextEdit::singleline(&mut input)
                        .desired_width(88.0)
                        .hint_text("平均滚数"),
                )
                .changed();
            ui.label("平均滚");
        });
        if input_changed {
            state.set_substat_baseline_input(stat, input);
        }
    }

    ui.separator();
    ui.heading("模拟参数");
    let mut trial_count = state.trial_count_input().to_string();
    if ui
        .horizontal(|ui| {
            ui.label("试验次数（1–100,000,000）");
            ui.add(
                egui::TextEdit::singleline(&mut trial_count)
                    .desired_width(120.0)
                    .hint_text("100000"),
            )
        })
        .inner
        .changed()
    {
        state.set_trial_count_input(trial_count);
    }
    let mut seed = state.seed_input().to_string();
    if ui
        .horizontal(|ui| {
            ui.label("随机种子（可选）");
            ui.add(
                egui::TextEdit::singleline(&mut seed)
                    .desired_width(120.0)
                    .hint_text("留空为随机"),
            )
        })
        .inner
        .changed()
    {
        state.set_seed_input(seed);
    }
    let mut thread_count = state.thread_count_input().to_string();
    if ui
        .horizontal(|ui| {
            ui.label(format!(
                "CPU 线程数（1–{MAX_THREAD_COUNT}，默认机器线程数一半）"
            ));
            ui.add(
                egui::TextEdit::singleline(&mut thread_count)
                    .desired_width(120.0)
                    .hint_text(default_thread_count().to_string()),
            )
        })
        .inner
        .changed()
    {
        state.set_thread_count_input(thread_count);
    }
    ui.horizontal(|ui| {
        if ui
            .add_enabled(!state.is_running(), egui::Button::new("开始模拟"))
            .clicked()
        {
            let _ = state.start_simulation();
        }
        if ui
            .add_enabled(state.is_running(), egui::Button::new("取消"))
            .clicked()
        {
            state.cancel_simulation();
        }
    });

    if !state.validation_errors().is_empty() {
        ui.colored_label(egui::Color32::LIGHT_RED, "配置存在无效选项");
        for error in state.validation_errors() {
            ui.label(format!("{error:?}"));
        }
    }
    if !state.warnings().is_empty() {
        ui.colored_label(egui::Color32::YELLOW, "该目标可达但极其稀有");
    }
    if state.start_error().is_some() {
        ui.colored_label(egui::Color32::LIGHT_RED, "模拟未启动，请检查输入");
    }
    if state.is_running() && !state.running_configuration_is_current() {
        ui.colored_label(
            egui::Color32::YELLOW,
            "配置已更改；当前运行仍使用启动时的不可变配置。",
        );
    }
}

fn draw_results(ui: &mut egui::Ui, state: &mut AppState) {
    ui.heading("模拟结果");
    if let Some(progress) = state.progress() {
        ui.add(egui::ProgressBar::new(progress.fraction()).show_percentage());
        ui.label(format!(
            "进度：{}/{}",
            progress.completed_trials(),
            progress.total_trials()
        ));
    }

    if state.strongbox_enabled() {
        ui.label("Strongbox：已启用，材料余数跨秘境领取保留");
    }

    match state.status() {
        RunStatus::Ready => ui.label("等待开始"),
        RunStatus::Running => ui.label("模拟运行中"),
        RunStatus::Completed => ui.label("模拟完成"),
        RunStatus::Canceled => ui.label("模拟已取消"),
    };

    if let Some(statistics) = state.last_result() {
        ui.separator();
        ui.label(format!("平均树脂：{:.1}", statistics.mean_resin()));
        ui.label(format!("中位数树脂：{:.1}", statistics.median_resin()));
        ui.label(format!("75%分位树脂：{:.1}", statistics.p75_resin()));
        ui.label(format!("90%分位树脂：{:.1}", statistics.p90_resin()));
        ui.label(format!("平均秘境次数：{:.2}", statistics.mean_claims()));
        ui.label(format!(
            "平均值标准误：{:.2}",
            statistics.standard_error_resin()
        ));
        ui.label(format!("完成试验：{}", statistics.completed_trials()));
    }
}
