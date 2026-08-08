use artifact_resin_simulator::{
    AppState, MainStat, OffSetArtifact, Rational, Slot, SlotMainStats, StrongboxMaterialPool,
    Substat, TargetConfig, bundled_catalog, legal_main_stats, sample_strongbox_artifact,
    simulate_trial,
};
use rand::{SeedableRng, rngs::StdRng};

fn base_config() -> (artifact_resin_simulator::Catalog, TargetConfig) {
    let catalog = bundled_catalog().expect("bundled catalog is valid");
    let domain = &catalog.domains()[0];
    let config = TargetConfig::new(
        domain.id().clone(),
        domain.sets()[0].id().clone(),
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

#[test]
fn strongbox_material_pool_consumes_exactly_three_and_carries_remainder() {
    let mut pool = StrongboxMaterialPool::new();
    assert_eq!(pool.material_count(), 0);
    pool.add_materials(8);
    assert_eq!(pool.material_count(), 8);

    assert!(pool.consume_exchange());
    assert_eq!(pool.material_count(), 5);
    pool.add_materials(1);
    assert_eq!(pool.material_count(), 6);
    assert!(pool.consume_exchange());
    assert_eq!(pool.material_count(), 3);
    assert!(pool.consume_exchange());
    assert_eq!(pool.material_count(), 0);
    assert!(!pool.consume_exchange());
}

#[test]
fn strongbox_output_uses_target_set_equal_slots_and_thirty_four_percent_four_lines() {
    let catalog = bundled_catalog().expect("bundled catalog is valid");
    let target_set = catalog.domains()[0].sets()[0].id();
    let mut rng = StdRng::seed_from_u64(0x57_000A);
    let mut line_counts = [0usize; 2];
    let mut slot_counts = [0usize; Slot::COUNT];

    for _ in 0..100_000 {
        let artifact = sample_strongbox_artifact(&mut rng, target_set);
        assert_eq!(artifact.set_id, *target_set);
        assert!(legal_main_stats(artifact.slot).contains(&artifact.main_stat()));
        slot_counts[artifact.slot.index()] += 1;
        line_counts[(artifact.initial_line_count() - 3) as usize] += 1;
    }

    for count in slot_counts {
        assert!((count as f64 / 100_000.0 - 0.2).abs() < 0.01);
    }
    assert!((line_counts[1] as f64 / 100_000.0 - 0.34).abs() < 0.01);
    assert!((line_counts[0] as f64 / 100_000.0 - 0.66).abs() < 0.01);
}

#[test]
fn target_configuration_persists_the_strongbox_toggle() {
    let (_, mut config) = base_config();
    assert!(!config.strongbox_enabled());
    config.set_strongbox_enabled(true);
    assert!(config.strongbox_enabled());
    assert!(
        !config
            .clone()
            .with_strongbox_enabled(false)
            .strongbox_enabled()
    );
}

#[test]
fn enabling_strongbox_reduces_a_seeded_main_stat_run() {
    let (catalog, config) = base_config();
    let without = simulate_trial(&catalog, &config, 0x5_1CE_400).expect("valid target");
    let with = simulate_trial(
        &catalog,
        &config.clone().with_strongbox_enabled(true),
        0x5_1CE_400,
    )
    .expect("valid target");

    assert!(
        with < without,
        "Strongbox should help this fixture: {with} vs {without}"
    );
}

#[test]
fn strongbox_respects_the_existing_off_set_slot() {
    let (catalog, mut config) = base_config();
    config.set_off_set(Some(OffSetArtifact::new(
        Slot::Flower,
        MainStat::FlatHp,
        [
            (Substat::FlatAtk, Rational::zero()),
            (Substat::FlatDef, Rational::zero()),
            (Substat::HpPercent, Rational::zero()),
            (Substat::AtkPercent, Rational::zero()),
        ],
    )));
    config.set_strongbox_enabled(true);

    let claims = simulate_trial(&catalog, &config, 0x5_1CE_402).expect("valid target");
    assert!(claims > 0);
}

#[test]
fn strongbox_substat_trials_remain_seeded_and_reproducible() {
    let (catalog, mut config) = base_config();
    config.set_substat_baseline(
        Substat::CritRate,
        Rational::from_decimal_str("0.5").unwrap(),
    );
    config.set_strongbox_enabled(true);

    let first = simulate_trial(&catalog, &config, 0x5_1CE_401).expect("valid target");
    let second = simulate_trial(&catalog, &config, 0x5_1CE_401).expect("valid target");
    assert_eq!(first, second);
    assert!(first > 0);
}

#[test]
fn app_state_exposes_the_strongbox_toggle_without_starting_a_run() {
    let mut app = AppState::new(bundled_catalog().expect("bundled catalog is valid"));
    assert!(!app.strongbox_enabled());
    app.set_strongbox_enabled(true);
    assert!(app.strongbox_enabled());
}
