use std::ops::{Index, IndexMut};

use serde::{Deserialize, Serialize};

use crate::catalog::{ArtifactSetId, Catalog, DomainId};
use crate::constants::legal_main_stats;
use crate::substats::{Rational, Substat, SubstatBaselines};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Slot {
    Flower,
    Plume,
    Sands,
    Goblet,
    Circlet,
}

impl Slot {
    pub const ALL: [Self; 5] = [
        Self::Flower,
        Self::Plume,
        Self::Sands,
        Self::Goblet,
        Self::Circlet,
    ];
    pub const COUNT: usize = Self::ALL.len();

    pub const fn index(self) -> usize {
        match self {
            Self::Flower => 0,
            Self::Plume => 1,
            Self::Sands => 2,
            Self::Goblet => 3,
            Self::Circlet => 4,
        }
    }

    pub const fn name_zh(self) -> &'static str {
        match self {
            Self::Flower => "生之花",
            Self::Plume => "死之羽",
            Self::Sands => "时之沙",
            Self::Goblet => "空之杯",
            Self::Circlet => "理之冠",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MainStat {
    FlatHp,
    FlatAtk,
    FlatDef,
    HpPercent,
    AtkPercent,
    DefPercent,
    EnergyRecharge,
    ElementalMastery,
    PyroDamage,
    HydroDamage,
    AnemoDamage,
    ElectroDamage,
    CryoDamage,
    GeoDamage,
    DendroDamage,
    PhysicalDamage,
    CritRate,
    CritDamage,
    HealingBonus,
}

impl MainStat {
    pub const fn name_zh(self) -> &'static str {
        match self {
            Self::FlatHp => "生命值",
            Self::FlatAtk => "攻击力",
            Self::FlatDef => "防御力",
            Self::HpPercent => "生命值%",
            Self::AtkPercent => "攻击力%",
            Self::DefPercent => "防御力%",
            Self::EnergyRecharge => "元素充能效率",
            Self::ElementalMastery => "元素精通",
            Self::PyroDamage => "火元素伤害加成",
            Self::HydroDamage => "水元素伤害加成",
            Self::AnemoDamage => "风元素伤害加成",
            Self::ElectroDamage => "雷元素伤害加成",
            Self::CryoDamage => "冰元素伤害加成",
            Self::GeoDamage => "岩元素伤害加成",
            Self::DendroDamage => "草元素伤害加成",
            Self::PhysicalDamage => "物理伤害加成",
            Self::CritRate => "暴击率",
            Self::CritDamage => "暴击伤害",
            Self::HealingBonus => "治疗加成",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SlotMainStats([MainStat; Slot::COUNT]);

impl SlotMainStats {
    pub const fn new(stats: [MainStat; Slot::COUNT]) -> Self {
        Self(stats)
    }

    pub const fn get(self, slot: Slot) -> MainStat {
        self.0[slot.index()]
    }

    pub const fn as_array(self) -> [MainStat; Slot::COUNT] {
        self.0
    }
}

impl Index<Slot> for SlotMainStats {
    type Output = MainStat;

    fn index(&self, slot: Slot) -> &Self::Output {
        &self.0[slot.index()]
    }
}

impl IndexMut<Slot> for SlotMainStats {
    fn index_mut(&mut self, slot: Slot) -> &mut Self::Output {
        &mut self.0[slot.index()]
    }
}

impl Default for SlotMainStats {
    fn default() -> Self {
        Self::new([
            MainStat::FlatHp,
            MainStat::FlatAtk,
            MainStat::HpPercent,
            MainStat::PyroDamage,
            MainStat::CritRate,
        ])
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct OffSetSubstat {
    stat: Substat,
    value: Rational,
}

impl OffSetSubstat {
    pub const fn new(stat: Substat, value: Rational) -> Self {
        Self { stat, value }
    }

    pub const fn stat(&self) -> Substat {
        self.stat
    }

    pub const fn value(&self) -> Rational {
        self.value
    }
}

impl From<(Substat, Rational)> for OffSetSubstat {
    fn from((stat, value): (Substat, Rational)) -> Self {
        Self::new(stat, value)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct OffSetArtifact {
    slot: Slot,
    main_stat: MainStat,
    substats: Vec<OffSetSubstat>,
}

impl OffSetArtifact {
    pub fn new<I, S>(slot: Slot, main_stat: MainStat, substats: S) -> Self
    where
        I: Into<OffSetSubstat>,
        S: IntoIterator<Item = I>,
    {
        Self {
            slot,
            main_stat,
            substats: substats.into_iter().map(Into::into).collect(),
        }
    }

    pub fn slot(&self) -> Slot {
        self.slot
    }

    pub const fn main_stat(&self) -> MainStat {
        self.main_stat
    }

    pub fn substats(&self) -> &[OffSetSubstat] {
        &self.substats
    }

    pub fn substat_value(&self, stat: Substat) -> Option<Rational> {
        self.substats
            .iter()
            .find(|substat| substat.stat() == stat)
            .map(OffSetSubstat::value)
    }

    pub fn normalized_rolls(&self, stat: Substat) -> Rational {
        self.substats
            .iter()
            .filter(|substat| substat.stat() == stat)
            .fold(Rational::zero(), |total, substat| {
                total + substat.value() / stat.average_tier_value()
            })
    }

    pub fn normalized_roll_vector(&self) -> [Rational; Substat::COUNT] {
        std::array::from_fn(|index| self.normalized_rolls(Substat::ALL[index]))
    }
}

// Keep the conventional spelling available to callers while using the task's
// terminology in the primary type name.
pub type OffsetArtifact = OffSetArtifact;
pub type OffsetSubstat = OffSetSubstat;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TargetConfig {
    domain_id: DomainId,
    target_set_id: ArtifactSetId,
    main_stats: SlotMainStats,
    #[serde(default)]
    substat_baselines: SubstatBaselines,
    #[serde(default)]
    off_set: Option<OffSetArtifact>,
    #[serde(default)]
    strongbox_enabled: bool,
}

impl TargetConfig {
    pub fn new(
        domain_id: impl Into<DomainId>,
        target_set_id: impl Into<ArtifactSetId>,
        main_stats: SlotMainStats,
    ) -> Self {
        Self {
            domain_id: domain_id.into(),
            target_set_id: target_set_id.into(),
            main_stats,
            substat_baselines: SubstatBaselines::empty(),
            off_set: None,
            strongbox_enabled: false,
        }
    }

    pub fn with_substat_baselines(
        domain_id: impl Into<DomainId>,
        target_set_id: impl Into<ArtifactSetId>,
        main_stats: SlotMainStats,
        substat_baselines: SubstatBaselines,
    ) -> Self {
        Self {
            domain_id: domain_id.into(),
            target_set_id: target_set_id.into(),
            main_stats,
            substat_baselines,
            off_set: None,
            strongbox_enabled: false,
        }
    }

    pub fn with_off_set(
        domain_id: impl Into<DomainId>,
        target_set_id: impl Into<ArtifactSetId>,
        main_stats: SlotMainStats,
        substat_baselines: SubstatBaselines,
        off_set: Option<OffSetArtifact>,
    ) -> Self {
        Self {
            domain_id: domain_id.into(),
            target_set_id: target_set_id.into(),
            main_stats,
            substat_baselines,
            off_set,
            strongbox_enabled: false,
        }
    }

    pub fn with_substat_baselines_and_off_set(
        domain_id: impl Into<DomainId>,
        target_set_id: impl Into<ArtifactSetId>,
        main_stats: SlotMainStats,
        substat_baselines: SubstatBaselines,
        off_set: Option<OffSetArtifact>,
    ) -> Self {
        Self::with_off_set(
            domain_id,
            target_set_id,
            main_stats,
            substat_baselines,
            off_set,
        )
    }

    pub fn with_off_set_artifact(mut self, off_set: Option<OffSetArtifact>) -> Self {
        self.off_set = off_set;
        self
    }

    pub fn domain_id(&self) -> &DomainId {
        &self.domain_id
    }

    pub fn target_set_id(&self) -> &ArtifactSetId {
        &self.target_set_id
    }

    pub fn main_stats(&self) -> SlotMainStats {
        self.main_stats
    }

    pub const fn substat_baselines(&self) -> SubstatBaselines {
        self.substat_baselines
    }

    pub fn off_set(&self) -> Option<&OffSetArtifact> {
        self.off_set.as_ref()
    }

    pub fn off_set_artifact(&self) -> Option<&OffSetArtifact> {
        self.off_set()
    }

    pub const fn strongbox_enabled(&self) -> bool {
        self.strongbox_enabled
    }

    pub fn with_strongbox_enabled(mut self, enabled: bool) -> Self {
        self.strongbox_enabled = enabled;
        self
    }

    pub fn set_strongbox_enabled(&mut self, enabled: bool) {
        self.strongbox_enabled = enabled;
    }

    pub fn set_off_set(&mut self, off_set: Option<OffSetArtifact>) {
        self.off_set = off_set;
    }

    pub fn set_off_set_artifact(&mut self, off_set: Option<OffSetArtifact>) {
        self.set_off_set(off_set);
    }

    pub fn set_substat_baseline(&mut self, stat: Substat, baseline: Rational) {
        self.substat_baselines.set(stat, baseline);
    }

    pub fn clear_substat_baseline(&mut self, stat: Substat) {
        self.substat_baselines.clear(stat);
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TrialRequest {
    config: TargetConfig,
    trial_count: usize,
    seed: Option<u64>,
    #[serde(default)]
    thread_count: Option<usize>,
}

impl TrialRequest {
    pub fn new(config: TargetConfig, trial_count: usize, seed: Option<u64>) -> Self {
        Self {
            config,
            trial_count,
            seed,
            thread_count: None,
        }
    }

    /// Overrides the worker thread count; `None` uses the default of half the
    /// machine's logical CPU count.
    pub fn with_thread_count(mut self, thread_count: usize) -> Self {
        self.thread_count = Some(thread_count);
        self
    }

    pub fn config(&self) -> &TargetConfig {
        &self.config
    }

    pub fn trial_count(&self) -> usize {
        self.trial_count
    }

    pub fn seed(&self) -> Option<u64> {
        self.seed
    }

    pub fn thread_count(&self) -> Option<usize> {
        self.thread_count
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ValidationError {
    UnknownDomain(DomainId),
    TargetSetNotInDomain(ArtifactSetId),
    IllegalMainStat {
        slot: Slot,
        main_stat: MainStat,
    },
    InvalidOffSetMainStat {
        slot: Slot,
        main_stat: MainStat,
    },
    InvalidOffSetSubstatCount {
        count: usize,
    },
    DuplicateOffSetSubstat {
        stat: Substat,
    },
    OffSetSubstatMatchesMainStat {
        stat: Substat,
        main_stat: MainStat,
    },
    InvalidOffSetSubstatInput {
        index: usize,
        stat: Substat,
        input: String,
    },
    InvalidOffSetSubstatValue {
        stat: Substat,
        value: Rational,
    },
    OffSetSubstatValueExceedsMaximum {
        stat: Substat,
        value: Rational,
        maximum: Rational,
    },
    InvalidSubstatBaseline {
        stat: Substat,
        baseline: Rational,
    },
    InvalidSubstatBaselineInput {
        stat: Substat,
        input: String,
    },
    UnreachableSubstatBaseline {
        stat: Substat,
        baseline: Rational,
        maximum: Rational,
    },
    UnreachableSubstatCombination {
        stats: Vec<Substat>,
    },
    TrialCountMustBePositive,
}

impl ValidationError {
    pub fn slot(&self) -> Option<Slot> {
        match self {
            Self::IllegalMainStat { slot, .. } | Self::InvalidOffSetMainStat { slot, .. } => {
                Some(*slot)
            }
            Self::UnknownDomain(_)
            | Self::TargetSetNotInDomain(_)
            | Self::InvalidOffSetSubstatCount { .. }
            | Self::DuplicateOffSetSubstat { .. }
            | Self::OffSetSubstatMatchesMainStat { .. }
            | Self::InvalidOffSetSubstatInput { .. }
            | Self::InvalidOffSetSubstatValue { .. }
            | Self::OffSetSubstatValueExceedsMaximum { .. }
            | Self::InvalidSubstatBaseline { .. }
            | Self::InvalidSubstatBaselineInput { .. }
            | Self::UnreachableSubstatBaseline { .. }
            | Self::UnreachableSubstatCombination { .. }
            | Self::TrialCountMustBePositive => None,
        }
    }
}

pub fn validate_target_config(
    catalog: &Catalog,
    config: &TargetConfig,
) -> Result<(), Vec<ValidationError>> {
    let mut errors = Vec::new();
    let domain = catalog.domain(config.domain_id());

    if let Some(domain) = domain {
        if !domain
            .sets()
            .iter()
            .any(|set| set.id() == config.target_set_id())
        {
            errors.push(ValidationError::TargetSetNotInDomain(
                config.target_set_id().clone(),
            ));
        }
    } else {
        errors.push(ValidationError::UnknownDomain(config.domain_id().clone()));
    }

    for slot in Slot::ALL {
        let main_stat = config.main_stats().get(slot);
        if !legal_main_stats(slot).contains(&main_stat) {
            errors.push(ValidationError::IllegalMainStat { slot, main_stat });
        }
    }

    if let Some(off_set) = config.off_set() {
        if !legal_main_stats(off_set.slot()).contains(&off_set.main_stat()) {
            errors.push(ValidationError::InvalidOffSetMainStat {
                slot: off_set.slot(),
                main_stat: off_set.main_stat(),
            });
        }
        if off_set.substats().len() != 4 {
            errors.push(ValidationError::InvalidOffSetSubstatCount {
                count: off_set.substats().len(),
            });
        }

        let mut seen = Vec::new();
        for substat in off_set.substats() {
            if seen.contains(&substat.stat()) {
                errors.push(ValidationError::DuplicateOffSetSubstat {
                    stat: substat.stat(),
                });
            } else {
                seen.push(substat.stat());
            }
            if substat.stat().main_stat() == off_set.main_stat() {
                errors.push(ValidationError::OffSetSubstatMatchesMainStat {
                    stat: substat.stat(),
                    main_stat: off_set.main_stat(),
                });
            }
            if !substat.value().is_nonnegative() {
                errors.push(ValidationError::InvalidOffSetSubstatValue {
                    stat: substat.stat(),
                    value: substat.value(),
                });
            } else {
                let maximum = substat.stat().theoretical_max_single_artifact_value();
                if substat.value() > maximum {
                    errors.push(ValidationError::OffSetSubstatValueExceedsMaximum {
                        stat: substat.stat(),
                        value: substat.value(),
                        maximum,
                    });
                }
            }
        }
    }

    for (stat, baseline) in config.substat_baselines().iter() {
        if !baseline.is_positive() {
            errors.push(ValidationError::InvalidSubstatBaseline { stat, baseline });
        }
    }

    if errors.is_empty() && !config.substat_baselines().is_empty() {
        let report = crate::feasibility::check_reachability(config);
        if !report.is_reachable() {
            for (stat, baseline) in config.substat_baselines().iter() {
                let maximum = report.maximum_for(stat);
                if baseline > maximum {
                    errors.push(ValidationError::UnreachableSubstatBaseline {
                        stat,
                        baseline,
                        maximum,
                    });
                }
            }
            if errors.is_empty() {
                errors.push(ValidationError::UnreachableSubstatCombination {
                    stats: config
                        .substat_baselines()
                        .iter()
                        .map(|(stat, _)| stat)
                        .collect(),
                });
            }
        }
    }

    errors.is_empty().then_some(()).ok_or(errors)
}

impl ValidationError {
    pub fn is_substat_reachability_failure(&self) -> bool {
        matches!(
            self,
            Self::UnreachableSubstatBaseline { .. } | Self::UnreachableSubstatCombination { .. }
        )
    }
}

pub(crate) fn validate_trial_request(
    catalog: &Catalog,
    request: &TrialRequest,
) -> Result<(), Vec<ValidationError>> {
    let mut errors = validate_target_config(catalog, request.config())
        .err()
        .unwrap_or_default();
    if request.trial_count() == 0 {
        errors.push(ValidationError::TrialCountMustBePositive);
    }
    errors.is_empty().then_some(()).ok_or(errors)
}
