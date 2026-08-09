use crate::config::{MainStat, Slot};
use crate::substats::Substat;

pub const RESIN_PER_CLAIM: u32 = 20;
pub const DOMAIN_SET_WEIGHT: u32 = 1;
pub const DOMAIN_SLOT_WEIGHT: u32 = 1;
pub const DOMAIN_SET_WEIGHTS: [(usize, u32); 2] = [(0, DOMAIN_SET_WEIGHT), (1, DOMAIN_SET_WEIGHT)];
pub const DOMAIN_SLOT_WEIGHTS: [(usize, u32); 5] = [
    (0, DOMAIN_SLOT_WEIGHT),
    (1, DOMAIN_SLOT_WEIGHT),
    (2, DOMAIN_SLOT_WEIGHT),
    (3, DOMAIN_SLOT_WEIGHT),
    (4, DOMAIN_SLOT_WEIGHT),
];
pub const EXTRA_FIVE_STAR_WEIGHT: u32 = 13;
pub const EXTRA_FIVE_STAR_TOTAL_WEIGHT: u32 = 200;
pub const DEFAULT_TRIAL_COUNT: usize = 100_000;
pub const MAX_THREAD_COUNT: usize = 256;
pub const ARTIFACT_THREE_LINE_WEIGHT: u32 = 80;
pub const ARTIFACT_FOUR_LINE_WEIGHT: u32 = 20;
pub const ARTIFACT_LINE_TOTAL_WEIGHT: u32 = 100;
pub const STRONGBOX_ARTIFACT_THREE_LINE_WEIGHT: u32 = 66;
pub const STRONGBOX_ARTIFACT_FOUR_LINE_WEIGHT: u32 = 34;
pub const SUBSTAT_ROLL_TIER_TOTAL_WEIGHT: u32 = 4;
pub const SUBSTAT_TYPE_WEIGHTS: [(Substat, u32); Substat::COUNT] = [
    (Substat::FlatHp, 6),
    (Substat::FlatAtk, 6),
    (Substat::FlatDef, 6),
    (Substat::HpPercent, 4),
    (Substat::AtkPercent, 4),
    (Substat::DefPercent, 4),
    (Substat::ElementalMastery, 4),
    (Substat::EnergyRecharge, 4),
    (Substat::CritRate, 3),
    (Substat::CritDamage, 3),
];

const FLOWER_MAIN_STATS: [MainStat; 1] = [MainStat::FlatHp];
const PLUME_MAIN_STATS: [MainStat; 1] = [MainStat::FlatAtk];
const SANDS_MAIN_STATS: [MainStat; 5] = [
    MainStat::HpPercent,
    MainStat::AtkPercent,
    MainStat::DefPercent,
    MainStat::EnergyRecharge,
    MainStat::ElementalMastery,
];
const GOBLET_MAIN_STATS: [MainStat; 12] = [
    MainStat::HpPercent,
    MainStat::AtkPercent,
    MainStat::DefPercent,
    MainStat::PyroDamage,
    MainStat::HydroDamage,
    MainStat::AnemoDamage,
    MainStat::ElectroDamage,
    MainStat::CryoDamage,
    MainStat::GeoDamage,
    MainStat::DendroDamage,
    MainStat::PhysicalDamage,
    MainStat::ElementalMastery,
];
const CIRCLET_MAIN_STATS: [MainStat; 7] = [
    MainStat::HpPercent,
    MainStat::AtkPercent,
    MainStat::DefPercent,
    MainStat::CritRate,
    MainStat::CritDamage,
    MainStat::HealingBonus,
    MainStat::ElementalMastery,
];

const FLOWER_MAIN_STAT_WEIGHTS: [(MainStat, u32); 1] = [(MainStat::FlatHp, 1)];
const PLUME_MAIN_STAT_WEIGHTS: [(MainStat, u32); 1] = [(MainStat::FlatAtk, 1)];
const SANDS_MAIN_STAT_WEIGHTS: [(MainStat, u32); 5] = [
    (MainStat::HpPercent, 8),
    (MainStat::AtkPercent, 8),
    (MainStat::DefPercent, 8),
    (MainStat::EnergyRecharge, 3),
    (MainStat::ElementalMastery, 3),
];
const GOBLET_MAIN_STAT_WEIGHTS: [(MainStat, u32); 12] = [
    (MainStat::HpPercent, 77),
    (MainStat::AtkPercent, 77),
    (MainStat::DefPercent, 76),
    (MainStat::PyroDamage, 20),
    (MainStat::HydroDamage, 20),
    (MainStat::AnemoDamage, 20),
    (MainStat::ElectroDamage, 20),
    (MainStat::CryoDamage, 20),
    (MainStat::GeoDamage, 20),
    (MainStat::DendroDamage, 20),
    (MainStat::PhysicalDamage, 20),
    (MainStat::ElementalMastery, 10),
];
const CIRCLET_MAIN_STAT_WEIGHTS: [(MainStat, u32); 7] = [
    (MainStat::HpPercent, 22),
    (MainStat::AtkPercent, 22),
    (MainStat::DefPercent, 22),
    (MainStat::CritRate, 10),
    (MainStat::CritDamage, 10),
    (MainStat::HealingBonus, 10),
    (MainStat::ElementalMastery, 4),
];

pub fn legal_main_stats(slot: Slot) -> &'static [MainStat] {
    match slot {
        Slot::Flower => &FLOWER_MAIN_STATS,
        Slot::Plume => &PLUME_MAIN_STATS,
        Slot::Sands => &SANDS_MAIN_STATS,
        Slot::Goblet => &GOBLET_MAIN_STATS,
        Slot::Circlet => &CIRCLET_MAIN_STATS,
    }
}

pub fn main_stat_weights(slot: Slot) -> &'static [(MainStat, u32)] {
    match slot {
        Slot::Flower => &FLOWER_MAIN_STAT_WEIGHTS,
        Slot::Plume => &PLUME_MAIN_STAT_WEIGHTS,
        Slot::Sands => &SANDS_MAIN_STAT_WEIGHTS,
        Slot::Goblet => &GOBLET_MAIN_STAT_WEIGHTS,
        Slot::Circlet => &CIRCLET_MAIN_STAT_WEIGHTS,
    }
}
