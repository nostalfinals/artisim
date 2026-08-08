use std::ops::{Index, IndexMut};

use serde::{Deserialize, Serialize};

use crate::catalog::{ArtifactSetId, Catalog, DomainId};
use crate::constants::legal_main_stats;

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
pub struct TargetConfig {
    domain_id: DomainId,
    target_set_id: ArtifactSetId,
    main_stats: SlotMainStats,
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
        }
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
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TrialRequest {
    config: TargetConfig,
    trial_count: usize,
    seed: Option<u64>,
}

impl TrialRequest {
    pub fn new(config: TargetConfig, trial_count: usize, seed: Option<u64>) -> Self {
        Self {
            config,
            trial_count,
            seed,
        }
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
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ValidationError {
    UnknownDomain(DomainId),
    TargetSetNotInDomain(ArtifactSetId),
    IllegalMainStat { slot: Slot, main_stat: MainStat },
    TrialCountMustBePositive,
}

impl ValidationError {
    pub fn slot(&self) -> Option<Slot> {
        match self {
            Self::IllegalMainStat { slot, .. } => Some(*slot),
            Self::UnknownDomain(_)
            | Self::TargetSetNotInDomain(_)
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

    errors.is_empty().then_some(()).ok_or(errors)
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
