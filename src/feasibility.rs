use std::collections::HashSet;

use crate::config::{MainStat, OffSetArtifact, Slot, TargetConfig};
use crate::substats::{Rational, Substat, SubstatBaselines, SubstatRollVector};

type RollCountVector = [u8; Substat::COUNT];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FeasibilityReport {
    reachable: bool,
    maximums: [Rational; Substat::COUNT],
}

impl FeasibilityReport {
    pub const fn is_reachable(&self) -> bool {
        self.reachable
    }

    pub const fn maximum_for(&self, stat: Substat) -> Rational {
        self.maximums[stat.index()]
    }
}

pub fn check_reachability(config: &TargetConfig) -> FeasibilityReport {
    let baselines = config.substat_baselines();
    let offset = config.off_set();
    let farmed_slots: Vec<Slot> = Slot::ALL
        .into_iter()
        .filter(|slot| offset.is_none_or(|artifact| artifact.slot() != *slot))
        .collect();
    let mut maximum_scores = [0u16; Substat::COUNT];
    // A four-line +20 artifact has one initial roll on each visible type and
    // five further rolls. It dominates every three-line outcome for lower-bound
    // reachability, so the exact search can use only this maximal line state.
    let mut piece_options: Vec<Vec<RollCountVector>> = Vec::with_capacity(farmed_slots.len());

    for slot in farmed_slots {
        let score_options =
            attainable_four_line_roll_vectors(config.main_stats().get(slot), baselines);
        for stat in Substat::ALL {
            let index = stat.index();
            let slot_maximum = score_options
                .iter()
                .map(|option| option[index])
                .max()
                .unwrap_or(0);
            maximum_scores[index] = maximum_scores[index].saturating_add(slot_maximum);
        }
        piece_options.push(
            score_options
                .into_iter()
                // All rolls are assigned their 100%-tier value for an existence
                // check; a baseline therefore only needs this minimum roll count.
                .map(|option| std::array::from_fn(|index| (option[index] / 100) as u8))
                .collect(),
        );
    }

    let maximums = std::array::from_fn(|index| {
        let farmed = Rational::new(maximum_scores[index] as i128, 85);
        offset.map_or(farmed, |artifact| {
            farmed + artifact.normalized_rolls(Substat::ALL[index])
        })
    });
    if baselines.is_empty() {
        return FeasibilityReport {
            reachable: true,
            maximums,
        };
    }

    let mut required = [0u8; Substat::COUNT];
    for (stat, baseline) in baselines.iter() {
        if baseline > maximums[stat.index()] {
            return FeasibilityReport {
                reachable: false,
                maximums,
            };
        }
        let offset_value = offset.map(|artifact| artifact.normalized_rolls(stat));
        let Some(required_points) = required_score_points(baseline, offset_value) else {
            return FeasibilityReport {
                reachable: false,
                maximums,
            };
        };
        required[stat.index()] =
            (required_points / 100 + u16::from(!required_points.is_multiple_of(100))) as u8;
    }

    let selected: Vec<Substat> = baselines.iter().map(|(stat, _)| stat).collect();
    let minimum_rolls: u32 = selected
        .iter()
        .map(|stat| u32::from(required[stat.index()]))
        .sum();
    if minimum_rolls > (piece_options.len() as u32 * 9) {
        return FeasibilityReport {
            reachable: false,
            maximums,
        };
    }

    let remaining = remaining_maxima(&piece_options, &selected);
    let remaining_total = remaining_total_rolls(&piece_options);
    let mut search = ReachabilitySearch {
        options: &piece_options,
        selected: &selected,
        required: &required,
        remaining: &remaining,
        remaining_total: &remaining_total,
        visited: HashSet::new(),
    };
    let reachable = search.search(0, [0; Substat::COUNT]);

    FeasibilityReport {
        reachable,
        maximums,
    }
}

fn required_score_points(baseline: Rational, offset: Option<Rational>) -> Option<u16> {
    if !baseline.is_nonnegative() {
        return None;
    }
    let residual = match offset {
        Some(contribution) if baseline <= contribution => Rational::zero(),
        Some(contribution) => baseline.checked_sub(contribution)?,
        None => baseline,
    };
    if !residual.is_positive() {
        return Some(0);
    }
    u16::try_from(residual.ceil_mul_positive(85)?).ok()
}

/// Returns legal +20 roll-score vectors for one artifact. Four-line outcomes dominate
/// three-line outcomes for lower-bound reachability, but both are enumerated here so the
/// initial-line and available-upgrade rules remain explicit.
pub fn attainable_roll_vectors(
    main_stat: MainStat,
    baselines: SubstatBaselines,
) -> Vec<SubstatRollVector> {
    let allowed: Vec<Substat> = Substat::ALL
        .into_iter()
        .filter(|stat| stat.main_stat() != main_stat)
        .collect();
    let selected: Vec<Substat> = baselines.iter().map(|(stat, _)| stat).collect();
    let mut visible_sets = Vec::new();
    collect_combinations(&allowed, 0, &mut Vec::new(), &mut visible_sets);

    attainable_vectors_for_extra_rolls(&visible_sets, &selected, &[4, 5])
}

fn attainable_four_line_roll_vectors(
    main_stat: MainStat,
    baselines: SubstatBaselines,
) -> Vec<SubstatRollVector> {
    let allowed: Vec<Substat> = Substat::ALL
        .into_iter()
        .filter(|stat| stat.main_stat() != main_stat)
        .collect();
    let selected: Vec<Substat> = baselines.iter().map(|(stat, _)| stat).collect();
    let mut visible_sets = Vec::new();
    collect_combinations(&allowed, 0, &mut Vec::new(), &mut visible_sets);
    attainable_vectors_for_extra_rolls(&visible_sets, &selected, &[5])
}

fn attainable_vectors_for_extra_rolls(
    visible_sets: &[Vec<Substat>],
    selected: &[Substat],
    extra_rolls: &[u8],
) -> Vec<SubstatRollVector> {
    let mut vectors = HashSet::new();
    for visible in visible_sets {
        let selected_visible: Vec<Substat> = visible
            .iter()
            .copied()
            .filter(|stat| selected.contains(stat))
            .collect();
        if selected_visible.is_empty() {
            vectors.insert([0; Substat::COUNT]);
            continue;
        }

        for extra in extra_rolls {
            let mut extras = vec![0u8; selected_visible.len()];
            distribute_extra_rolls(&selected_visible, 0, *extra, &mut extras, &mut vectors);
        }
    }
    vectors.into_iter().collect()
}

fn collect_combinations(
    allowed: &[Substat],
    start: usize,
    chosen: &mut Vec<Substat>,
    output: &mut Vec<Vec<Substat>>,
) {
    if chosen.len() == 4 {
        output.push(chosen.clone());
        return;
    }
    let remaining = 4 - chosen.len();
    for index in start..=allowed.len() - remaining {
        chosen.push(allowed[index]);
        collect_combinations(allowed, index + 1, chosen, output);
        chosen.pop();
    }
}

fn distribute_extra_rolls(
    selected: &[Substat],
    index: usize,
    remaining: u8,
    extras: &mut [u8],
    output: &mut HashSet<SubstatRollVector>,
) {
    if index + 1 == selected.len() {
        extras[index] = remaining;
        let mut vector = [0u16; Substat::COUNT];
        for (stat, extra) in selected.iter().zip(extras.iter()) {
            vector[stat.index()] = (1 + *extra as u16) * 100;
        }
        output.insert(vector);
        return;
    }

    for extra in 0..=remaining {
        extras[index] = extra;
        distribute_extra_rolls(selected, index + 1, remaining - extra, extras, output);
    }
}

fn remaining_maxima(
    options: &[Vec<RollCountVector>],
    selected: &[Substat],
) -> Vec<RollCountVector> {
    let mut maxima: Vec<RollCountVector> = vec![[0u8; Substat::COUNT]; options.len() + 1];
    for index in (0..options.len()).rev() {
        maxima[index] = maxima[index + 1];
        for stat in selected {
            let stat_index = stat.index();
            let piece_maximum = options[index]
                .iter()
                .map(|option| option[stat_index])
                .max()
                .unwrap_or(0);
            maxima[index][stat_index] = maxima[index][stat_index].saturating_add(piece_maximum);
        }
    }
    maxima
}

fn remaining_total_rolls(options: &[Vec<RollCountVector>]) -> Vec<u16> {
    let mut totals = vec![0u16; options.len() + 1];
    for index in (0..options.len()).rev() {
        let piece_maximum = options[index]
            .iter()
            .map(|option| option.iter().copied().map(u16::from).sum())
            .max()
            .unwrap_or(0);
        totals[index] = totals[index + 1].saturating_add(piece_maximum);
    }
    totals
}

struct ReachabilitySearch<'a> {
    options: &'a [Vec<RollCountVector>],
    selected: &'a [Substat],
    required: &'a RollCountVector,
    remaining: &'a [RollCountVector],
    remaining_total: &'a [u16],
    visited: HashSet<(usize, RollCountVector)>,
}

impl ReachabilitySearch<'_> {
    fn search(&mut self, slot_index: usize, state: RollCountVector) -> bool {
        if self
            .selected
            .iter()
            .all(|stat| state[stat.index()] >= self.required[stat.index()])
        {
            return true;
        }
        let deficit_total: u16 = self
            .selected
            .iter()
            .map(|stat| u16::from(self.required[stat.index()].saturating_sub(state[stat.index()])))
            .sum();
        if slot_index == self.options.len()
            || deficit_total > self.remaining_total[slot_index]
            || self.selected.iter().any(|stat| {
                state[stat.index()].saturating_add(self.remaining[slot_index][stat.index()])
                    < self.required[stat.index()]
            })
        {
            return false;
        }
        if !self.visited.insert((slot_index, state)) {
            return false;
        }

        let mut indices: Vec<usize> = (0..self.options[slot_index].len()).collect();
        indices.sort_unstable_by(|left, right| {
            let left_score = self.option_priority(&self.options[slot_index][*left], &state);
            let right_score = self.option_priority(&self.options[slot_index][*right], &state);
            right_score.cmp(&left_score)
        });

        for option_index in indices {
            let option = self.options[slot_index][option_index];
            let mut combined = state;
            for stat in self.selected {
                let index = stat.index();
                let value = state[index]
                    .saturating_add(option[index])
                    .min(self.required[index]);
                combined[index] = value;
            }
            if self.search(slot_index + 1, combined) {
                return true;
            }
        }
        false
    }

    fn option_priority(&self, option: &RollCountVector, state: &RollCountVector) -> u32 {
        self.selected
            .iter()
            .map(|stat| {
                let index = stat.index();
                u32::from(option[index].min(self.required[index].saturating_sub(state[index])))
            })
            .sum()
    }
}

pub(crate) fn pareto_prune(
    mut states: Vec<SubstatRollVector>,
    selected: &[Substat],
) -> Vec<SubstatRollVector> {
    if states.len() < 2 || selected.is_empty() {
        states.sort_unstable();
        states.dedup();
        return states;
    }

    states.sort_unstable_by(|left, right| {
        for stat in selected {
            let ordering = right[stat.index()].cmp(&left[stat.index()]);
            if ordering != std::cmp::Ordering::Equal {
                return ordering;
            }
        }
        left.cmp(right)
    });
    states.dedup();

    let mut frontier: Vec<SubstatRollVector> = Vec::with_capacity(states.len());
    'candidate: for state in states {
        if frontier.iter().any(|other| {
            selected
                .iter()
                .all(|stat| other[stat.index()] >= state[stat.index()])
        }) {
            continue 'candidate;
        }
        frontier.push(state);
    }
    frontier
}

pub fn combination_feasible(
    candidates: &[Vec<SubstatRollVector>],
    baselines: &SubstatBaselines,
) -> bool {
    combination_feasible_with_off_set(candidates, baselines, None)
}

pub fn combination_feasible_with_off_set(
    candidates: &[Vec<SubstatRollVector>],
    baselines: &SubstatBaselines,
    off_set: Option<&OffSetArtifact>,
) -> bool {
    let expected_slots = Slot::COUNT - usize::from(off_set.is_some());
    if candidates.len() != expected_slots {
        return false;
    }
    if candidates.iter().any(Vec::is_empty) {
        return false;
    }
    if baselines.is_empty() {
        return true;
    }

    let selected: Vec<Substat> = baselines.iter().map(|(stat, _)| stat).collect();
    let mut required = [0u16; Substat::COUNT];
    for (stat, baseline) in baselines.iter() {
        let offset_value = off_set.map(|artifact| artifact.normalized_rolls(stat));
        let Some(points) = required_score_points(baseline, offset_value) else {
            return false;
        };
        required[stat.index()] = points;
    }

    let mut states = vec![[0u16; Substat::COUNT]];
    for slot_candidates in candidates {
        let mut next = HashSet::new();
        for state in &states {
            for candidate in slot_candidates {
                let mut combined = *state;
                for stat in &selected {
                    let index = stat.index();
                    combined[index] = combined[index]
                        .saturating_add(candidate[index])
                        .min(required[index]);
                }
                next.insert(combined);
            }
        }
        states = pareto_prune(next.into_iter().collect(), &selected);
        if states.is_empty() {
            return false;
        }
    }

    states.iter().any(|state| {
        selected
            .iter()
            .all(|stat| state[stat.index()] >= required[stat.index()])
    })
}

pub fn combination_feasible_with_offset(
    candidates: &[Vec<SubstatRollVector>],
    baselines: &SubstatBaselines,
    offset: Option<&OffSetArtifact>,
) -> bool {
    combination_feasible_with_off_set(candidates, baselines, offset)
}
