use artifact_resin_simulator::{
    AppState, MainStat, OffSetArtifact, Rational, Slot, SlotMainStats, StartError, Substat,
    SubstatBaselines, SubstatRollVector, TargetConfig, bundled_catalog, check_reachability,
    combination_feasible_with_off_set, validate_target_config,
};

fn base_config() -> (artifact_resin_simulator::Catalog, TargetConfig) {
    let catalog = bundled_catalog().expect("bundled catalog is valid");
    let domain = &catalog.domains()[0];
    let config = TargetConfig::new(
        domain.id().clone(),
        domain.sets()[0].id().clone(),
        SlotMainStats::default(),
    );
    (catalog, config)
}

fn off_set(slot: Slot, main_stat: MainStat, values: [(Substat, Rational); 4]) -> OffSetArtifact {
    OffSetArtifact::new(slot, main_stat, values)
}

fn zero_substats(main_stat: MainStat) -> [(Substat, Rational); 4] {
    Substat::ALL
        .into_iter()
        .filter(|stat| stat.main_stat() != main_stat)
        .take(4)
        .map(|stat| (stat, Rational::zero()))
        .collect::<Vec<_>>()
        .try_into()
        .expect("four legal substats")
}

fn baselines(pairs: &[(Substat, &str)]) -> SubstatBaselines {
    let mut result = SubstatBaselines::empty();
    for (stat, value) in pairs {
        result.set(
            *stat,
            Rational::from_decimal_str(value).expect("test baseline is valid"),
        );
    }
    result
}

#[test]
fn off_set_values_convert_from_actual_values_to_normalized_rolls() {
    let crit_rate_average = Substat::CritRate.average_tier_value();
    let energy_recharge_average = Substat::EnergyRecharge.average_tier_value();
    let artifact = off_set(
        Slot::Flower,
        MainStat::FlatHp,
        [
            (Substat::CritRate, crit_rate_average * 2),
            (
                Substat::EnergyRecharge,
                energy_recharge_average / Rational::new(2, 1),
            ),
            (Substat::FlatAtk, Rational::zero()),
            (Substat::FlatDef, Rational::new(1, 2)),
        ],
    );

    assert_eq!(artifact.slot(), Slot::Flower);
    assert_eq!(artifact.main_stat(), MainStat::FlatHp);
    assert_eq!(
        artifact.normalized_rolls(Substat::CritRate),
        Rational::new(2, 1)
    );
    assert_eq!(
        artifact.normalized_rolls(Substat::EnergyRecharge),
        Rational::new(1, 2)
    );
    assert_eq!(
        artifact.normalized_rolls(Substat::FlatAtk),
        Rational::zero()
    );
}

#[test]
fn off_set_validation_rejects_slot_main_conflicts_duplicates_negative_and_excess_values() {
    let (catalog, mut config) = base_config();
    config.set_off_set(Some(off_set(
        Slot::Flower,
        MainStat::FlatHp,
        [
            (Substat::FlatHp, Rational::zero()),
            (Substat::FlatAtk, Rational::new(-1, 1)),
            (Substat::FlatAtk, Rational::zero()),
            (
                Substat::CritRate,
                Substat::CritRate.theoretical_max_single_artifact_value() + Rational::one(),
            ),
        ],
    )));

    let errors = validate_target_config(&catalog, &config).expect_err("off-set is invalid");
    assert!(errors.iter().any(|error| matches!(
        error,
        artifact_resin_simulator::ValidationError::OffSetSubstatMatchesMainStat { .. }
    )));
    assert!(errors.iter().any(|error| matches!(
        error,
        artifact_resin_simulator::ValidationError::DuplicateOffSetSubstat { .. }
    )));
    assert!(errors.iter().any(|error| matches!(
        error,
        artifact_resin_simulator::ValidationError::InvalidOffSetSubstatValue { .. }
    )));
    assert!(errors.iter().any(|error| matches!(
        error,
        artifact_resin_simulator::ValidationError::OffSetSubstatValueExceedsMaximum { .. }
    )));

    config.set_off_set(Some(off_set(
        Slot::Flower,
        MainStat::AtkPercent,
        zero_substats(MainStat::AtkPercent),
    )));
    let errors =
        validate_target_config(&catalog, &config).expect_err("flower main stat is illegal");
    assert!(errors.iter().any(|error| matches!(
        error,
        artifact_resin_simulator::ValidationError::InvalidOffSetMainStat { .. }
    )));
}

#[test]
fn off_set_combination_uses_four_farmed_slots_and_adds_fractional_contributions() {
    let off_set = off_set(
        Slot::Flower,
        MainStat::FlatHp,
        [
            (Substat::CritRate, Substat::CritRate.average_tier_value()),
            (
                Substat::EnergyRecharge,
                Substat::EnergyRecharge.average_tier_value(),
            ),
            (Substat::FlatAtk, Rational::zero()),
            (Substat::FlatDef, Rational::zero()),
        ],
    );
    let required = baselines(&[(Substat::CritRate, "2"), (Substat::EnergyRecharge, "2")]);
    let mut crit_candidate = SubstatRollVector::default();
    crit_candidate[Substat::CritRate.index()] = 100;
    let mut recharge_candidate = SubstatRollVector::default();
    recharge_candidate[Substat::EnergyRecharge.index()] = 100;
    let candidates = vec![
        vec![crit_candidate],
        vec![recharge_candidate],
        vec![[0; Substat::COUNT]],
        vec![[0; Substat::COUNT]],
    ];

    assert!(combination_feasible_with_off_set(
        &candidates,
        &required,
        Some(&off_set),
    ));
    assert!(!artifact_resin_simulator::combination_feasible(
        &candidates,
        &required,
    ));
}

#[test]
fn off_set_contribution_and_slot_exclusion_change_reachability() {
    let (catalog, mut config) = base_config();
    config.set_substat_baseline(Substat::CritRate, Rational::new(22, 1));
    assert!(validate_target_config(&catalog, &config).is_ok());

    config.set_off_set(Some(off_set(
        Slot::Flower,
        MainStat::FlatHp,
        zero_substats(MainStat::FlatHp),
    )));
    assert!(!check_reachability(&config).is_reachable());
    assert!(validate_target_config(&catalog, &config).is_err());

    let (catalog, mut config) = base_config();
    config.set_substat_baseline(Substat::CritRate, Rational::new(29, 1));
    assert!(validate_target_config(&catalog, &config).is_err());
    config.set_off_set(Some(off_set(
        Slot::Circlet,
        MainStat::HealingBonus,
        [
            (
                Substat::CritRate,
                Substat::CritRate.theoretical_max_single_artifact_value(),
            ),
            (Substat::FlatHp, Rational::zero()),
            (Substat::FlatAtk, Rational::zero()),
            (Substat::FlatDef, Rational::zero()),
        ],
    )));
    assert!(check_reachability(&config).is_reachable());
    assert!(validate_target_config(&catalog, &config).is_ok());
}

#[test]
fn every_off_set_slot_is_removed_from_main_stat_acquisition() {
    let (catalog, config) = base_config();
    for slot in Slot::ALL {
        let main_stat = artifact_resin_simulator::legal_main_stats(slot)[0];
        let mut configured = config.clone();
        configured.set_off_set(Some(off_set(slot, main_stat, zero_substats(main_stat))));
        assert!(validate_target_config(&catalog, &configured).is_ok());
        let first = artifact_resin_simulator::simulate_trial(
            &catalog,
            &configured,
            0x53_0000 + slot.index() as u64,
        )
        .expect("valid off-set target should complete");
        assert!(first > 0);
    }
}

#[test]
fn app_off_set_editor_validates_only_when_enabled() {
    let mut app = AppState::new(bundled_catalog().expect("bundled catalog is valid"));
    app.set_trial_count_input("1");
    app.set_off_set_enabled(true);
    app.set_off_set_substat(1, app.off_set_substat(0));
    let error = app
        .start_simulation()
        .expect_err("duplicate enabled off-set substats must be rejected");
    assert!(matches!(
        error,
        StartError::Validation(ref errors)
            if errors.iter().any(|error| matches!(
                error,
                artifact_resin_simulator::ValidationError::DuplicateOffSetSubstat { .. }
            ))
    ));

    app.set_off_set_enabled(false);
    app.set_off_set_value_input(0, "not-a-number");
    assert!(app.start_simulation().is_ok());
    app.cancel_simulation();
}

#[test]
fn off_set_fraction_overflow_is_reported_instead_of_panicking() {
    let mut app = AppState::new(bundled_catalog().expect("bundled catalog is valid"));
    app.set_trial_count_input("1");
    app.set_off_set_enabled(true);
    app.set_off_set_value_input(0, "1/-170141183460469231731687303715884105728");
    let error = app
        .start_simulation()
        .expect_err("an unrepresentable fraction should be rejected");
    assert!(matches!(
        error,
        StartError::Validation(ref errors)
            if errors.iter().any(|error| matches!(
                error,
                artifact_resin_simulator::ValidationError::InvalidOffSetSubstatInput { .. }
            ))
    ));
}

#[test]
fn high_precision_off_set_residuals_keep_exact_reachability() {
    let (catalog, mut config) = base_config();
    let normalized = Rational::from_decimal_str("1.00000000000000000001").unwrap();
    config.set_substat_baseline(
        Substat::CritRate,
        Rational::from_decimal_str("1.00000000000000000002").unwrap(),
    );
    config.set_off_set(Some(off_set(
        Slot::Flower,
        MainStat::FlatHp,
        [
            (
                Substat::CritRate,
                Substat::CritRate.average_tier_value() * normalized,
            ),
            (Substat::FlatAtk, Rational::zero()),
            (Substat::FlatDef, Rational::zero()),
            (Substat::HpPercent, Rational::zero()),
        ],
    )));
    assert!(validate_target_config(&catalog, &config).is_ok());
}

#[test]
fn off_set_can_supply_selected_baseline_without_leaking_when_disabled() {
    let (catalog, mut config) = base_config();
    config.set_substat_baseline(Substat::CritRate, Rational::new(1, 1));
    config.set_off_set(Some(off_set(
        Slot::Flower,
        MainStat::FlatHp,
        [
            (Substat::CritRate, Substat::CritRate.average_tier_value()),
            (Substat::FlatAtk, Rational::zero()),
            (Substat::FlatDef, Rational::zero()),
            (Substat::HpPercent, Rational::zero()),
        ],
    )));
    let with_offset = artifact_resin_simulator::simulate_trial(&catalog, &config, 0x530001)
        .expect("valid off-set target should complete");
    let mut disabled = config.clone();
    disabled.set_off_set(None);
    let without_offset = artifact_resin_simulator::simulate_trial(&catalog, &disabled, 0x530001)
        .expect("same target without off-set should complete");
    assert!(with_offset > 0 && without_offset > 0);
    assert_ne!(with_offset, without_offset);
}
