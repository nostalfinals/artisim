use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use eframe::egui;

use crate::catalog::{ArtifactSetId, Catalog, DomainId};
use crate::catalog_refresh::{
    CatalogCache, CatalogMetadata, CatalogOrigin, CatalogRefreshConfig, CatalogRefreshError,
    CatalogRefresher,
};
use crate::config::{
    MainStat, OffSetArtifact, Slot, SlotMainStats, TargetConfig, TrialRequest, ValidationError,
};
use crate::constants::{DEFAULT_TRIAL_COUNT, legal_main_stats};
use crate::feasibility::check_reachability;
use crate::simulation::{
    CancellationToken, CompletedStatistics, SimulationProgress, SimulationResult, run_simulation,
};
use crate::substats::{Rational, Substat, SubstatBaselines};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RunStatus {
    Ready,
    Running,
    Completed,
    Canceled,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StartError {
    AlreadyRunning,
    InvalidTrialCount,
    InvalidSeed,
    Validation(Vec<ValidationError>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CatalogRefreshStartError {
    AlreadyRunning,
    InvalidConfiguration(String),
    ApplicationDataDirectory(String),
}

struct RunningSimulation {
    cancellation: CancellationToken,
    receiver: mpsc::Receiver<WorkerMessage>,
    _worker: JoinHandle<()>,
}

enum WorkerMessage {
    Progress(SimulationProgress),
    Finished(Result<SimulationResult, Vec<ValidationError>>),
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
        let (domain_id, target_set_id) = {
            let domain = catalog
                .domains()
                .first()
                .expect("an application catalog must contain a domain");
            (domain.id().clone(), domain.sets()[0].id().clone())
        };
        Self {
            catalog: Arc::new(catalog),
            catalog_metadata: metadata,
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
            status: RunStatus::Ready,
            progress: None,
            last_result: None,
            validation_errors: Vec::new(),
            start_error: None,
            running: None,
        }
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
        self.strongbox_enabled = enabled;
        self.clear_configuration_errors();
    }

    pub fn set_off_set_enabled(&mut self, enabled: bool) {
        self.off_set_enabled = enabled;
        self.clear_configuration_errors();
    }

    pub fn off_set_slot(&self) -> Slot {
        self.off_set_slot
    }

    pub fn set_off_set_slot(&mut self, slot: Slot) {
        self.off_set_slot = slot;
        if !legal_main_stats(slot).contains(&self.off_set_main_stat) {
            self.off_set_main_stat = legal_main_stats(slot)[0];
        }
        self.clear_configuration_errors();
    }

    pub fn off_set_main_stat(&self) -> MainStat {
        self.off_set_main_stat
    }

    pub fn set_off_set_main_stat(&mut self, main_stat: MainStat) {
        if legal_main_stats(self.off_set_slot).contains(&main_stat) {
            self.off_set_main_stat = main_stat;
            self.clear_configuration_errors();
        }
    }

    pub fn off_set_substat(&self, index: usize) -> Substat {
        self.off_set_substats[index]
    }

    pub fn set_off_set_substat(&mut self, index: usize, stat: Substat) {
        self.off_set_substats[index] = stat;
        self.clear_configuration_errors();
    }

    pub fn off_set_value_input(&self, index: usize) -> &str {
        &self.off_set_value_inputs[index]
    }

    pub fn off_set_value_input_mut(&mut self, index: usize) -> &mut String {
        &mut self.off_set_value_inputs[index]
    }

    pub fn set_off_set_value_input(&mut self, index: usize, value: impl Into<String>) {
        self.off_set_value_inputs[index] = value.into();
        self.clear_configuration_errors();
    }

    pub fn trial_count_input(&self) -> &str {
        &self.trial_count_input
    }

    pub fn trial_count_input_mut(&mut self) -> &mut String {
        &mut self.trial_count_input
    }

    pub fn seed_input(&self) -> &str {
        &self.seed_input
    }

    pub fn seed_input_mut(&mut self) -> &mut String {
        &mut self.seed_input
    }

    pub fn set_trial_count_input(&mut self, value: impl Into<String>) {
        self.trial_count_input = value.into();
    }

    pub fn set_seed_input(&mut self, value: impl Into<String>) {
        self.seed_input = value.into();
    }

    pub fn set_domain(&mut self, domain_id: DomainId) {
        if let Some(domain) = self.catalog.domain(&domain_id) {
            self.domain_id = domain_id;
            self.target_set_id = domain.sets()[0].id().clone();
            self.clear_configuration_errors();
        }
    }

    pub fn set_target_set(&mut self, target_set_id: ArtifactSetId) {
        if self
            .catalog
            .domain(&self.domain_id)
            .is_some_and(|domain| domain.sets().iter().any(|set| set.id() == &target_set_id))
        {
            self.target_set_id = target_set_id;
            self.clear_configuration_errors();
        }
    }

    pub fn set_main_stat(&mut self, slot: Slot, main_stat: MainStat) {
        if legal_main_stats(slot).contains(&main_stat) {
            self.main_stats[slot] = main_stat;
            self.clear_configuration_errors();
        }
    }

    pub fn is_substat_selected(&self, stat: Substat) -> bool {
        self.substat_selected[stat.index()]
    }

    pub fn set_substat_selected(&mut self, stat: Substat, selected: bool) {
        self.substat_selected[stat.index()] = selected;
        self.clear_configuration_errors();
    }

    pub fn substat_baseline_input(&self, stat: Substat) -> &str {
        &self.substat_inputs[stat.index()]
    }

    pub fn substat_baseline_input_mut(&mut self, stat: Substat) -> &mut String {
        &mut self.substat_inputs[stat.index()]
    }

    pub fn set_substat_baseline_input(&mut self, stat: Substat, value: impl Into<String>) {
        self.substat_inputs[stat.index()] = value.into();
        self.clear_configuration_errors();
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

    fn clear_configuration_errors(&mut self) {
        self.validation_errors.clear();
        self.start_error = None;
        self.warnings.clear();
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
        self.clear_configuration_errors();
    }

    pub fn start_simulation(&mut self) -> Result<(), StartError> {
        if self.is_running() {
            let error = StartError::AlreadyRunning;
            self.start_error = Some(error.clone());
            return Err(error);
        }

        let trial_count = match self.trial_count_input.trim().parse::<usize>() {
            Ok(count) if count > 0 => count,
            _ => {
                let error = StartError::InvalidTrialCount;
                self.start_error = Some(error.clone());
                return Err(error);
            }
        };
        let seed = if self.seed_input.trim().is_empty() {
            None
        } else {
            match self.seed_input.trim().parse::<u64>() {
                Ok(seed) => Some(seed),
                Err(_) => {
                    let error = StartError::InvalidSeed;
                    self.start_error = Some(error.clone());
                    return Err(error);
                }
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
        let config = TargetConfig::with_off_set(
            self.domain_id.clone(),
            self.target_set_id.clone(),
            self.main_stats,
            substat_baselines,
            off_set,
        )
        .with_strongbox_enabled(self.strongbox_enabled);
        if let Err(errors) = crate::validate_target_config(&self.catalog, &config) {
            self.validation_errors = errors.clone();
            let error = StartError::Validation(errors);
            self.start_error = Some(error.clone());
            return Err(error);
        }

        self.warnings = substat_warnings(&config);
        let request = TrialRequest::new(config, trial_count, seed);
        let cancellation = CancellationToken::new();
        let worker_cancellation = cancellation.clone();
        let catalog = Arc::clone(&self.catalog);
        let (sender, receiver) = mpsc::channel();
        let worker = thread::spawn(move || {
            let result = run_simulation(request, &catalog, &worker_cancellation, |progress| {
                let _ = sender.send(WorkerMessage::Progress(progress));
            });
            let _ = sender.send(WorkerMessage::Finished(result));
        });

        self.validation_errors.clear();
        self.start_error = None;
        self.status = RunStatus::Running;
        self.progress = Some(SimulationProgress::new(0, trial_count));
        self.running = Some(RunningSimulation {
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
        let mut finished = None;
        if let Some(running) = &self.running {
            while let Ok(message) = running.receiver.try_recv() {
                match message {
                    WorkerMessage::Progress(progress) => self.progress = Some(progress),
                    WorkerMessage::Finished(result) => finished = Some(result),
                }
            }
        }

        if let Some(result) = finished {
            self.running.take();
            match result {
                Ok(SimulationResult::Completed(statistics)) => {
                    self.progress = Some(SimulationProgress::new(
                        statistics.completed_trials(),
                        statistics.completed_trials(),
                    ));
                    self.last_result = Some(statistics);
                    self.status = RunStatus::Completed;
                }
                Ok(SimulationResult::Canceled { completed_trials }) => {
                    if let Some(progress) = self.progress {
                        self.progress = Some(SimulationProgress::new(
                            completed_trials,
                            progress.total_trials(),
                        ));
                    }
                    self.status = RunStatus::Canceled;
                }
                Err(errors) => {
                    self.validation_errors = errors.clone();
                    self.start_error = Some(StartError::Validation(errors));
                    self.status = RunStatus::Ready;
                }
            }
        }
    }
}

impl Drop for AppState {
    fn drop(&mut self) {
        if let Some(running) = &self.running {
            running.cancellation.cancel();
        }
    }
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
            ui.separator();
            ui.columns(2, |columns| {
                draw_configuration(&mut columns[0], &mut self.state);
                draw_results(&mut columns[1], &mut self.state);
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
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt(("off-set-substat", index))
                    .selected_text(substat.name_zh())
                    .show_ui(ui, |ui| {
                        for stat in Substat::ALL {
                            ui.selectable_value(&mut substat, stat, stat.name_zh());
                        }
                    });
                ui.add(
                    egui::TextEdit::singleline(state.off_set_value_input_mut(index))
                        .desired_width(72.0),
                );
                ui.label("实际数值");
            });
            if substat != state.off_set_substat(index) {
                state.set_off_set_substat(index, substat);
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
    ui.label("目标副属性（平均滚数）");
    for stat in Substat::ALL {
        let mut selected = state.is_substat_selected(stat);
        ui.horizontal(|ui| {
            if ui.checkbox(&mut selected, stat.name_zh()).changed() {
                state.set_substat_selected(stat, selected);
            }
            let input = egui::TextEdit::singleline(state.substat_baseline_input_mut(stat))
                .desired_width(72.0);
            ui.add_enabled(selected, input);
            ui.label("平均滚");
        });
    }

    ui.separator();
    ui.label("模拟参数");
    ui.horizontal(|ui| {
        ui.label("试验次数");
        ui.text_edit_singleline(state.trial_count_input_mut());
    });
    ui.horizontal(|ui| {
        ui.label("随机种子（可选）");
        ui.text_edit_singleline(state.seed_input_mut());
    });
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
