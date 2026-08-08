use std::cmp::Ordering;
use std::fmt;
use std::ops::{Add, Div, Mul, Sub};

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::config::MainStat;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Rational {
    numerator: i128,
    denominator: i128,
}

impl Rational {
    pub const fn zero() -> Self {
        Self {
            numerator: 0,
            denominator: 1,
        }
    }

    pub const fn one() -> Self {
        Self {
            numerator: 1,
            denominator: 1,
        }
    }

    pub fn new(numerator: i128, denominator: i128) -> Self {
        Self::try_new(numerator, denominator)
            .expect("a rational value cannot be represented by i128")
    }

    pub fn try_new(numerator: i128, denominator: i128) -> Option<Self> {
        if denominator == 0 {
            return None;
        }
        if numerator == 0 {
            return Some(Self::zero());
        }

        // i128::MIN has no positive i128 counterpart. Reduce a factor of two
        // first when possible; otherwise this fraction cannot be normalized.
        let (mut numerator, mut denominator) = if denominator == i128::MIN {
            if numerator % 2 != 0 {
                return None;
            }
            (numerator / 2, denominator / 2)
        } else {
            (numerator, denominator)
        };
        if denominator < 0 {
            numerator = numerator.checked_neg()?;
            denominator = denominator.checked_neg()?;
        }
        let divisor = i128::try_from(gcd(numerator.unsigned_abs(), denominator as u128)).ok()?;
        Some(Self {
            numerator: numerator / divisor,
            denominator: denominator / divisor,
        })
    }

    pub const fn numerator(self) -> i128 {
        self.numerator
    }

    pub const fn denominator(self) -> i128 {
        self.denominator
    }

    pub const fn is_positive(self) -> bool {
        self.numerator > 0
    }

    pub const fn is_nonnegative(self) -> bool {
        self.numerator >= 0
    }

    pub fn ceil(self) -> i128 {
        if self.numerator >= 0 {
            let quotient = self.numerator / self.denominator;
            let remainder = self.numerator % self.denominator;
            quotient + i128::from(remainder != 0)
        } else {
            self.numerator / self.denominator
        }
    }

    pub fn ceil_mul_positive(self, factor: i128) -> Option<i128> {
        if self.numerator < 0 || !(0..=1_000_000).contains(&factor) {
            return None;
        }
        let numerator = self.numerator as u128;
        let denominator = self.denominator as u128;
        let factor = factor as u128;
        let whole = numerator / denominator;
        let remainder = numerator % denominator;
        let result = whole.checked_mul(factor)?;

        let mut fractional_quotient = 0u128;
        let mut fractional_remainder = 0u128;
        for _ in 0..factor {
            let threshold = denominator - fractional_remainder;
            if remainder >= threshold {
                fractional_remainder = remainder - threshold;
                fractional_quotient += 1;
            } else {
                fractional_remainder += remainder;
            }
        }
        let rounded_fraction = fractional_quotient + u128::from(fractional_remainder != 0);
        result
            .checked_add(rounded_fraction)
            .and_then(|value| i128::try_from(value).ok())
    }

    pub fn to_f64(self) -> f64 {
        self.numerator as f64 / self.denominator as f64
    }

    pub fn checked_mul_integer(self, factor: i128) -> Option<Self> {
        self.numerator
            .checked_mul(factor)
            .map(|numerator| Self::new(numerator, self.denominator))
    }

    pub fn checked_sub(self, rhs: Self) -> Option<Self> {
        let denominator_gcd =
            i128::try_from(gcd(self.denominator as u128, rhs.denominator as u128)).ok()?;
        let left_factor = rhs.denominator / denominator_gcd;
        let right_factor = self.denominator / denominator_gcd;
        let left = self.numerator.checked_mul(left_factor)?;
        let right = rhs.numerator.checked_mul(right_factor)?;
        let numerator = left.checked_sub(right)?;
        let denominator = right_factor.checked_mul(rhs.denominator)?;
        Self::try_new(numerator, denominator)
    }

    pub fn from_decimal_str(input: &str) -> Result<Self, RationalParseError> {
        let input = input.trim();
        if input.is_empty() {
            return Err(RationalParseError::InvalidFormat);
        }
        if let Some((numerator, denominator)) = input.split_once('/') {
            let numerator = parse_i128(numerator.trim())?;
            let denominator = parse_i128(denominator.trim())?;
            if denominator == 0 {
                return Err(RationalParseError::InvalidFormat);
            }
            return Self::try_new(numerator, denominator).ok_or(RationalParseError::OutOfRange);
        }

        let (negative, digits) = match input.as_bytes()[0] {
            b'-' => (true, &input[1..]),
            b'+' => (false, &input[1..]),
            _ => (false, input),
        };
        if digits.is_empty() {
            return Err(RationalParseError::InvalidFormat);
        }

        let mut parts = digits.split('.');
        let whole = parts.next().ok_or(RationalParseError::InvalidFormat)?;
        let fraction = parts.next();
        if parts.next().is_some()
            || (whole.is_empty() && fraction.is_none_or(|part| part.is_empty()))
            || !whole.bytes().all(|byte| byte.is_ascii_digit())
            || fraction.is_some_and(|part| !part.bytes().all(|byte| byte.is_ascii_digit()))
        {
            return Err(RationalParseError::InvalidFormat);
        }

        let fraction = fraction.unwrap_or("");
        let denominator = ten_to_the(fraction.len())?;
        let whole_value = if whole.is_empty() {
            0
        } else {
            parse_i128(whole)?
                .checked_mul(denominator)
                .ok_or(RationalParseError::OutOfRange)?
        };
        let fraction_value = if fraction.is_empty() {
            0
        } else {
            parse_i128(fraction)?
        };
        let numerator = whole_value
            .checked_add(fraction_value)
            .ok_or(RationalParseError::OutOfRange)?;
        Self::try_new(if negative { -numerator } else { numerator }, denominator)
            .ok_or(RationalParseError::OutOfRange)
    }
}

fn gcd(mut left: u128, mut right: u128) -> u128 {
    while right != 0 {
        let remainder = left % right;
        left = right;
        right = remainder;
    }
    left.max(1)
}

fn ten_to_the(power: usize) -> Result<i128, RationalParseError> {
    let mut value = 1i128;
    for _ in 0..power {
        value = value
            .checked_mul(10)
            .ok_or(RationalParseError::OutOfRange)?;
    }
    Ok(value)
}

fn parse_i128(input: &str) -> Result<i128, RationalParseError> {
    input
        .parse::<i128>()
        .map_err(|_| RationalParseError::OutOfRange)
}

fn compare_positive_fractions(
    mut left_numerator: u128,
    mut left_denominator: u128,
    mut right_numerator: u128,
    mut right_denominator: u128,
) -> Ordering {
    let mut reversed = false;
    loop {
        let left_quotient = left_numerator / left_denominator;
        let right_quotient = right_numerator / right_denominator;
        if left_quotient != right_quotient {
            let ordering = left_quotient.cmp(&right_quotient);
            return if reversed {
                ordering.reverse()
            } else {
                ordering
            };
        }

        let left_remainder = left_numerator % left_denominator;
        let right_remainder = right_numerator % right_denominator;
        if left_remainder == 0 || right_remainder == 0 {
            let ordering = match (left_remainder == 0, right_remainder == 0) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Less,
                (false, true) => Ordering::Greater,
                (false, false) => unreachable!("a zero remainder was expected"),
            };
            return if reversed {
                ordering.reverse()
            } else {
                ordering
            };
        }

        left_numerator = left_denominator;
        left_denominator = left_remainder;
        right_numerator = right_denominator;
        right_denominator = right_remainder;
        reversed = !reversed;
    }
}

impl Ord for Rational {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self.numerator.cmp(&0), other.numerator.cmp(&0)) {
            (Ordering::Less, Ordering::Greater | Ordering::Equal) => Ordering::Less,
            (Ordering::Greater | Ordering::Equal, Ordering::Less) => Ordering::Greater,
            (Ordering::Equal, Ordering::Equal) => Ordering::Equal,
            (Ordering::Equal, Ordering::Greater) => Ordering::Less,
            (Ordering::Greater, Ordering::Equal) => Ordering::Greater,
            (Ordering::Greater, Ordering::Greater) => compare_positive_fractions(
                self.numerator as u128,
                self.denominator as u128,
                other.numerator as u128,
                other.denominator as u128,
            ),
            (Ordering::Less, Ordering::Less) => compare_positive_fractions(
                other.numerator.unsigned_abs(),
                other.denominator as u128,
                self.numerator.unsigned_abs(),
                self.denominator as u128,
            ),
        }
    }
}

impl PartialOrd for Rational {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Add for Rational {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        Self::new(
            self.numerator * rhs.denominator + rhs.numerator * self.denominator,
            self.denominator * rhs.denominator,
        )
    }
}

impl Sub for Rational {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self::Output {
        Self::new(
            self.numerator * rhs.denominator - rhs.numerator * self.denominator,
            self.denominator * rhs.denominator,
        )
    }
}

impl Mul for Rational {
    type Output = Self;

    fn mul(self, rhs: Self) -> Self::Output {
        Self::new(
            self.numerator * rhs.numerator,
            self.denominator * rhs.denominator,
        )
    }
}

impl Mul<i128> for Rational {
    type Output = Self;

    fn mul(self, rhs: i128) -> Self::Output {
        Self::new(self.numerator * rhs, self.denominator)
    }
}

impl Div for Rational {
    type Output = Self;

    fn div(self, rhs: Self) -> Self::Output {
        Self::new(
            self.numerator * rhs.denominator,
            self.denominator * rhs.numerator,
        )
    }
}

impl fmt::Display for Rational {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.denominator == 1 {
            write!(formatter, "{}", self.numerator)
        } else {
            write!(formatter, "{}/{}", self.numerator, self.denominator)
        }
    }
}

impl Serialize for Rational {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Rational {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let text = String::deserialize(deserializer)?;
        Self::from_decimal_str(&text).map_err(D::Error::custom)
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum RationalParseError {
    InvalidFormat,
    OutOfRange,
}

impl fmt::Display for RationalParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFormat => formatter.write_str("invalid decimal rational"),
            Self::OutOfRange => formatter.write_str("decimal rational is out of range"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Substat {
    FlatHp,
    FlatAtk,
    FlatDef,
    HpPercent,
    AtkPercent,
    DefPercent,
    ElementalMastery,
    EnergyRecharge,
    CritRate,
    CritDamage,
}

impl Substat {
    pub const ALL: [Self; 10] = [
        Self::FlatHp,
        Self::FlatAtk,
        Self::FlatDef,
        Self::HpPercent,
        Self::AtkPercent,
        Self::DefPercent,
        Self::ElementalMastery,
        Self::EnergyRecharge,
        Self::CritRate,
        Self::CritDamage,
    ];
    pub const COUNT: usize = Self::ALL.len();

    pub const fn index(self) -> usize {
        match self {
            Self::FlatHp => 0,
            Self::FlatAtk => 1,
            Self::FlatDef => 2,
            Self::HpPercent => 3,
            Self::AtkPercent => 4,
            Self::DefPercent => 5,
            Self::ElementalMastery => 6,
            Self::EnergyRecharge => 7,
            Self::CritRate => 8,
            Self::CritDamage => 9,
        }
    }

    pub const fn name_zh(self) -> &'static str {
        match self {
            Self::FlatHp => "生命值",
            Self::FlatAtk => "攻击力",
            Self::FlatDef => "防御力",
            Self::HpPercent => "生命值%",
            Self::AtkPercent => "攻击力%",
            Self::DefPercent => "防御力%",
            Self::ElementalMastery => "元素精通",
            Self::EnergyRecharge => "元素充能效率",
            Self::CritRate => "暴击率",
            Self::CritDamage => "暴击伤害",
        }
    }

    pub const fn main_stat(self) -> MainStat {
        match self {
            Self::FlatHp => MainStat::FlatHp,
            Self::FlatAtk => MainStat::FlatAtk,
            Self::FlatDef => MainStat::FlatDef,
            Self::HpPercent => MainStat::HpPercent,
            Self::AtkPercent => MainStat::AtkPercent,
            Self::DefPercent => MainStat::DefPercent,
            Self::ElementalMastery => MainStat::ElementalMastery,
            Self::EnergyRecharge => MainStat::EnergyRecharge,
            Self::CritRate => MainStat::CritRate,
            Self::CritDamage => MainStat::CritDamage,
        }
    }

    pub fn max_tier_value(self) -> Rational {
        match self {
            Self::FlatHp => Rational::new(1195, 4),
            Self::FlatAtk => Rational::new(389, 20),
            Self::FlatDef => Rational::new(463, 20),
            Self::HpPercent | Self::AtkPercent => Rational::new(583, 100),
            Self::DefPercent => Rational::new(729, 100),
            Self::ElementalMastery => Rational::new(2331, 100),
            Self::EnergyRecharge => Rational::new(648, 100),
            Self::CritRate => Rational::new(389, 100),
            Self::CritDamage => Rational::new(777, 100),
        }
    }

    pub fn average_tier_value(self) -> Rational {
        self.max_tier_value() * Rational::new(17, 20)
    }

    pub fn value_for_roll_score(self, score: u16) -> Rational {
        self.max_tier_value() * Rational::new(score as i128, 100)
    }

    pub fn normalized_rolls_for_score(score: u16) -> Rational {
        Rational::new(score as i128, 85)
    }

    pub fn theoretical_max_single_artifact_value(self) -> Rational {
        // A four-line artifact has one initial roll and five +20 upgrades;
        // concentrating every roll on one stat is the single-artifact maximum.
        self.max_tier_value() * 6
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub enum RollTier {
    Seventy,
    Eighty,
    Ninety,
    Hundred,
}

impl RollTier {
    pub const ALL: [Self; 4] = [Self::Seventy, Self::Eighty, Self::Ninety, Self::Hundred];

    pub const fn percent(self) -> u8 {
        match self {
            Self::Seventy => 70,
            Self::Eighty => 80,
            Self::Ninety => 90,
            Self::Hundred => 100,
        }
    }
}

pub type SubstatRollVector = [u16; Substat::COUNT];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SubstatBaselines {
    values: [Option<Rational>; Substat::COUNT],
}

impl SubstatBaselines {
    pub const fn empty() -> Self {
        Self {
            values: [None; Substat::COUNT],
        }
    }

    pub const fn new(values: [Option<Rational>; Substat::COUNT]) -> Self {
        Self { values }
    }

    pub fn from_pairs(pairs: &[(Substat, Rational)]) -> Self {
        let mut baselines = Self::empty();
        for (stat, value) in pairs {
            baselines.set(*stat, *value);
        }
        baselines
    }

    pub fn set(&mut self, stat: Substat, baseline: Rational) {
        self.values[stat.index()] = Some(baseline);
    }

    pub fn clear(&mut self, stat: Substat) {
        self.values[stat.index()] = None;
    }

    pub const fn get(self, stat: Substat) -> Option<Rational> {
        self.values[stat.index()]
    }

    pub const fn is_selected(self, stat: Substat) -> bool {
        self.values[stat.index()].is_some()
    }

    pub fn selected_count(self) -> usize {
        self.values.iter().flatten().count()
    }

    pub fn is_empty(self) -> bool {
        self.selected_count() == 0
    }

    pub const fn as_array(self) -> [Option<Rational>; Substat::COUNT] {
        self.values
    }

    pub fn iter(self) -> impl Iterator<Item = (Substat, Rational)> {
        Substat::ALL
            .into_iter()
            .filter_map(move |stat| self.get(stat).map(|value| (stat, value)))
    }

    pub fn required_tier_points(self, stat: Substat) -> Option<Rational> {
        self.get(stat)
            .and_then(|baseline| baseline.checked_mul_integer(85))
    }

    pub fn is_met(self, stat: Substat, score: u16) -> bool {
        self.get(stat)
            .is_some_and(|baseline| Rational::new(score as i128, 85) >= baseline)
    }
}

impl Default for SubstatBaselines {
    fn default() -> Self {
        Self::empty()
    }
}
