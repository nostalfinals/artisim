use artifact_resin_simulator::{
    CancellationToken, MainStat, Rational, RollTier, SlotMainStats, Substat, SubstatBaselines,
    SubstatRollVector, TargetConfig, TrialRequest, aggregate_claims, bundled_catalog,
    combination_feasible, enhance_artifact, run_simulation, sample_domain_artifact,
    sample_substat_types, simulate_trial, validate_target_config,
};
use rand::{SeedableRng, rngs::StdRng};

fn base_config() -> (artifact_resin_simulator::Catalog, TargetConfig) {
    let catalog = bundled_catalog().expect("bundled catalog is valid");
    let domain = &catalog.domains()[0];
    let set = &domain.sets()[0];
    let config = TargetConfig::new(
        domain.id().clone(),
        set.id().clone(),
        SlotMainStats::new([
            MainStat::FlatHp,
            MainStat::FlatAtk,
            MainStat::AtkPercent,
            MainStat::PyroDamage,
            MainStat::CritRate,
        ]),
    );
    (catalog, config)
}

fn baselines(pairs: &[(Substat, &str)]) -> SubstatBaselines {
    let mut result = SubstatBaselines::empty();
    for (stat, value) in pairs {
        result.set(
            *stat,
            Rational::from_decimal_str(value).expect("test baseline is a decimal"),
        );
    }
    result
}

#[test]
fn substat_rational_comparisons_and_large_boundaries_are_numeric_and_safe() {
    assert!(Rational::new(401, 100) < Rational::new(384, 17));
    assert!(Rational::new(-3, 5) < Rational::new(-1, 2));
    assert_eq!(Rational::new(17, 34), Rational::new(1, 2));

    let (catalog, mut config) = base_config();
    config.set_substat_baseline(
        Substat::CritRate,
        Rational::from_decimal_str("170141183460469231731687303715884105727").unwrap(),
    );
    let errors = validate_target_config(&catalog, &config).expect_err("baseline is unreachable");
    assert!(
        errors
            .iter()
            .any(|error| error.is_substat_reachability_failure())
    );
}

#[test]
fn substat_roll_values_use_exact_average_roll_normalization() {
    assert_eq!(Substat::FlatHp.max_tier_value(), Rational::new(1195, 4));
    assert_eq!(
        Substat::CritDamage.max_tier_value(),
        Rational::new(777, 100)
    );
    assert_eq!(
        Substat::FlatHp.average_tier_value(),
        Rational::new(20315, 80)
    );
    assert_eq!(Substat::normalized_rolls_for_score(85), Rational::one());
    assert_eq!(
        Substat::normalized_rolls_for_score(255),
        Rational::new(3, 1)
    );
    assert_eq!(RollTier::ALL.len(), 4);
    assert_eq!(RollTier::Seventy.percent(), 70);
    assert_eq!(RollTier::Hundred.percent(), 100);
}

#[test]
fn substat_generation_has_four_visible_distinct_types_and_legal_main_exclusion() {
    let catalog = bundled_catalog().unwrap();
    let domain = &catalog.domains()[0];
    let mut rng = StdRng::seed_from_u64(0x5AB5_7A7E);
    let mut saw_three = false;
    let mut saw_four = false;

    for _ in 0..2_000 {
        let artifact = sample_domain_artifact(&mut rng, domain);
        saw_three |= artifact.initial_line_count() == 3;
        saw_four |= artifact.initial_line_count() == 4;
        let visible = artifact.visible_substats();
        for (index, stat) in visible.iter().enumerate() {
            assert!(!visible[..index].contains(stat));
            assert_ne!(stat.main_stat(), artifact.main_stat());
        }
        for (index, roll) in artifact.substats().iter().enumerate() {
            assert_eq!(roll.stat(), visible[index]);
            if artifact.initial_line_count() == 3 && index == 3 {
                assert_eq!(roll.roll_count(), 0);
                assert_eq!(roll.roll_score(), 0);
            } else {
                assert_eq!(roll.roll_count(), 1);
                assert!(
                    RollTier::ALL
                        .iter()
                        .any(|tier| tier.percent() as u16 == roll.roll_score())
                );
            }
        }
    }
    assert!(saw_three && saw_four);
}

#[test]
fn substat_generation_rates_match_weights_lines_and_initial_tiers() {
    let catalog = bundled_catalog().unwrap();
    let domain = &catalog.domains()[0];
    let mut rng = StdRng::seed_from_u64(0x57A7_1E55);
    let mut first_counts = [0usize; Substat::COUNT];
    let mut tier_counts = [0usize; 4];
    let mut line_counts = [0usize; 2];
    for _ in 0..100_000 {
        let types = sample_substat_types(&mut rng, MainStat::PyroDamage);
        first_counts[types[0].index()] += 1;
        let artifact = sample_domain_artifact(&mut rng, domain);
        line_counts[(artifact.initial_line_count() - 3) as usize] += 1;
        for (index, roll) in artifact.substats().iter().enumerate() {
            if artifact.initial_line_count() == 3 && index == 3 {
                continue;
            }
            let tier_index = RollTier::ALL
                .iter()
                .position(|tier| tier.percent() as u16 == roll.roll_score())
                .expect("initial roll is one tier");
            tier_counts[tier_index] += 1;
        }
    }
    assert!((line_counts[0] as f64 / 100_000.0 - 0.8).abs() < 0.02);
    assert!((line_counts[1] as f64 / 100_000.0 - 0.2).abs() < 0.02);
    assert!((first_counts[Substat::FlatHp.index()] as f64 / 100_000.0 - 6.0 / 44.0).abs() < 0.01);
    let tier_total: usize = tier_counts.iter().sum();
    for count in tier_counts {
        assert!((count as f64 / tier_total as f64 - 0.25).abs() < 0.01);
    }
}

#[test]
fn substat_enhancement_targeting_is_uniform_across_visible_types() {
    let drop = artifact_resin_simulator::ArtifactDrop::from_visible_substats(
        "test-set".into(),
        artifact_resin_simulator::Slot::Flower,
        MainStat::PyroDamage,
        4,
        [
            Substat::FlatHp,
            Substat::FlatAtk,
            Substat::FlatDef,
            Substat::HpPercent,
        ],
    )
    .unwrap();
    let mut rng = StdRng::seed_from_u64(0x7A12_1E55);
    let mut upgrade_counts = [0usize; 4];
    for _ in 0..20_000 {
        let enhanced = enhance_artifact(&mut rng, &drop);
        for (index, roll) in enhanced.substats().iter().enumerate() {
            upgrade_counts[index] += roll.roll_count() as usize - 1;
        }
    }
    let total: usize = upgrade_counts.iter().sum();
    assert_eq!(total, 100_000);
    for count in upgrade_counts {
        assert!((count as f64 / total as f64 - 0.25).abs() < 0.015);
    }
}

#[test]
fn substat_enhancement_unlocks_three_line_artifacts_and_adds_uniform_rolls() {
    let catalog = bundled_catalog().unwrap();
    let domain = &catalog.domains()[0];
    let mut rng = StdRng::seed_from_u64(0x20_20_20);
    let mut three_line = None;
    let mut four_line = None;
    for _ in 0..10_000 {
        let artifact = sample_domain_artifact(&mut rng, domain);
        match artifact.initial_line_count() {
            3 if three_line.is_none() => three_line = Some(artifact),
            4 if four_line.is_none() => four_line = Some(artifact),
            _ => {}
        }
        if three_line.is_some() && four_line.is_some() {
            break;
        }
    }

    let mut enhance_rng = StdRng::seed_from_u64(0x00E1_1E20);
    let enhanced_three = enhance_artifact(
        &mut enhance_rng,
        three_line.as_ref().expect("three-line fixture"),
    );
    assert_eq!(enhanced_three.total_roll_count(), 8);
    assert!(enhanced_three.substats()[3].roll_count() >= 1);
    assert!(
        enhanced_three
            .substats()
            .iter()
            .all(|roll| roll.roll_count() >= 1)
    );

    let enhanced_four = enhance_artifact(
        &mut enhance_rng,
        four_line.as_ref().expect("four-line fixture"),
    );
    assert_eq!(enhanced_four.total_roll_count(), 9);
    assert!(
        enhanced_four
            .substats()
            .iter()
            .all(|roll| roll.roll_count() >= 1)
    );
    assert!(
        enhanced_four
            .substats()
            .iter()
            .any(|roll| roll.roll_count() > 1)
    );
}

#[test]
fn substat_candidate_threshold_counts_visible_locked_fourth_type() {
    let catalog = bundled_catalog().unwrap();
    let domain = &catalog.domains()[0];
    let mut rng = StdRng::seed_from_u64(0xCAAD_1DA7);
    let artifact = (0..10_000)
        .map(|_| sample_domain_artifact(&mut rng, domain))
        .find(|artifact| artifact.initial_line_count() == 3)
        .expect("three-line fixture");
    let visible = artifact.visible_substats();

    let one = baselines(&[(visible[3], "1")]);
    assert!(artifact.is_candidate(&one));
    let other = Substat::ALL
        .iter()
        .copied()
        .find(|stat| {
            *stat != visible[0] && *stat != visible[1] && *stat != visible[2] && *stat != visible[3]
        })
        .expect("another substat");
    let two = baselines(&[(visible[0], "1"), (other, "1")]);
    assert!(artifact.is_candidate(&two));
    let locked_counts = baselines(&[(visible[0], "1"), (visible[3], "1")]);
    assert!(artifact.is_candidate(&locked_counts));
    let other_two = Substat::ALL
        .iter()
        .copied()
        .find(|stat| {
            *stat != visible[0]
                && *stat != visible[1]
                && *stat != visible[2]
                && *stat != visible[3]
                && *stat != other
        })
        .expect("a second other substat");
    let three = baselines(&[(visible[0], "1"), (other, "1"), (other_two, "1")]);
    assert!(!artifact.is_candidate(&three));
}

#[test]
fn feasibility_rejects_impossible_baseline_but_accepts_complementary_targets() {
    let (catalog, mut config) = base_config();
    config.set_substat_baseline(Substat::CritRate, Rational::from_decimal_str("40").unwrap());
    let errors = validate_target_config(&catalog, &config).expect_err("40 rolls cannot fit");
    assert!(
        errors
            .iter()
            .any(|error| error.is_substat_reachability_failure())
    );

    let mut possible = base_config().1;
    possible.set_substat_baseline(
        Substat::CritRate,
        Rational::from_decimal_str("1.5").unwrap(),
    );
    possible.set_substat_baseline(
        Substat::EnergyRecharge,
        Rational::from_decimal_str("1.5").unwrap(),
    );
    assert!(validate_target_config(&catalog, &possible).is_ok());

    let selected = baselines(&[(Substat::CritRate, "2"), (Substat::CritDamage, "2")]);
    let mut first = SubstatRollVector::default();
    first[Substat::CritRate.index()] = 200;
    first[Substat::CritDamage.index()] = 100;
    let mut second = SubstatRollVector::default();
    second[Substat::CritRate.index()] = 100;
    second[Substat::CritDamage.index()] = 200;
    let mut candidates = vec![vec![first], vec![second]];
    candidates.extend((0..3).map(|_| vec![[0; Substat::COUNT]]));
    assert!(combination_feasible(&candidates, &selected));
}

#[test]
fn feasibility_handles_all_selected_substats_without_float_rounding() {
    let (catalog, mut config) = base_config();
    for stat in Substat::ALL {
        config.set_substat_baseline(stat, Rational::from_decimal_str("0.25").unwrap());
    }
    assert!(validate_target_config(&catalog, &config).is_ok());
}

#[test]
fn feasibility_handles_main_stat_conflicts_across_slots() {
    let (catalog, mut config) = base_config();
    config.set_substat_baseline(Substat::FlatHp, Rational::from_decimal_str("1").unwrap());
    assert!(validate_target_config(&catalog, &config).is_ok());

    config.set_substat_baseline(Substat::CritRate, Rational::from_decimal_str("1").unwrap());
    assert!(validate_target_config(&catalog, &config).is_ok());
}

#[test]
fn feasibility_rejects_ten_stat_targets_when_required_rolls_exceed_all_five_artifacts() {
    let (catalog, mut config) = base_config();
    for stat in Substat::ALL {
        config.set_substat_baseline(stat, Rational::from_decimal_str("5").unwrap());
    }
    assert!(validate_target_config(&catalog, &config).is_err());
}

#[test]
fn feasibility_decides_reachable_ten_stat_targets_promptly() {
    let (catalog, mut config) = base_config();
    for stat in Substat::ALL {
        config.set_substat_baseline(stat, Rational::from_decimal_str("3").unwrap());
    }
    assert!(validate_target_config(&catalog, &config).is_ok());
}

#[test]
fn feasibility_handles_high_reachable_ten_stat_targets_without_exhaustion() {
    let catalog = bundled_catalog().unwrap();
    for baseline in ["4", "4.5"] {
        let mut config = base_config().1;
        for stat in Substat::ALL {
            config.set_substat_baseline(stat, Rational::from_decimal_str(baseline).unwrap());
        }
        let result = validate_target_config(&catalog, &config);
        assert!(result.is_ok(), "{baseline}: {result:?}");
    }
}

#[test]
fn substat_simulation_is_seeded_and_runs_candidate_combination_checks() {
    let (catalog, mut config) = base_config();
    config.set_substat_baseline(
        Substat::CritRate,
        Rational::from_decimal_str("0.5").unwrap(),
    );
    let first = simulate_trial(&catalog, &config, 0x51CE_0202).expect("reachable target");
    let second = simulate_trial(&catalog, &config, 0x51CE_0202).expect("same target");
    assert_eq!(first, second);
    assert!(first > 0);

    let request = TrialRequest::new(config, 8, Some(0x51CE_0202));
    let result = run_simulation(request, &catalog, &CancellationToken::new(), |_| {})
        .expect("request is valid");
    match result {
        artifact_resin_simulator::SimulationResult::Completed(stats) => {
            assert_eq!(stats.completed_trials(), 8);
        }
        artifact_resin_simulator::SimulationResult::Canceled { .. } => {
            panic!("the seeded short run should complete")
        }
    }
}

#[test]
fn substat_baseline_inputs_are_fractional_and_ignored_when_unselected() {
    let mut app = artifact_resin_simulator::AppState::new(bundled_catalog().unwrap());
    app.set_substat_selected(Substat::CritRate, true);
    app.set_substat_baseline_input(Substat::CritRate, "2.25");
    assert_eq!(app.substat_baseline_input(Substat::CritRate), "2.25");
    assert!(app.substat_baselines().is_selected(Substat::CritRate));
    app.set_substat_selected(Substat::CritRate, false);
    assert!(!app.substat_baselines().is_selected(Substat::CritRate));
}

#[test]
fn slice2_keeps_existing_aggregation_contract() {
    let stats = aggregate_claims(&[1, 2, 4]).unwrap();
    assert_eq!(stats.completed_trials(), 3);
    assert!(stats.mean_resin() > 0.0);
}
