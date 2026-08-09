use std::time::{Duration, Instant};

use artifact_resin_simulator::{
    AppState, CancellationToken, MAX_THREAD_COUNT, MainStat, RESIN_PER_CLAIM, RunStatus,
    SimulationResult, Slot, SlotMainStats, TargetConfig, TrialRequest, aggregate_claims,
    bundled_catalog, default_thread_count, legal_main_stats, run_simulation,
    sample_domain_artifact, sample_domain_claim, validate_target_config,
};
use rand::{SeedableRng, rngs::StdRng};

fn main_only_config() -> (artifact_resin_simulator::Catalog, TargetConfig) {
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

#[test]
fn default_thread_count_is_within_the_supported_range() {
    assert!((1..=MAX_THREAD_COUNT).contains(&default_thread_count()));
}

#[test]
fn bundled_catalog_has_usable_domains_and_two_sets() {
    let catalog = bundled_catalog().expect("bundled catalog is valid");

    assert_eq!(catalog.domains().len(), 20);
    for domain in catalog.domains() {
        assert_eq!(domain.sets().len(), 2);
        assert_ne!(domain.sets()[0].id(), domain.sets()[1].id());
        assert!(!domain.name_zh().is_empty());
    }
}

#[test]
fn configuration_accepts_legal_main_stats_and_rejects_wrong_slot_stats() {
    let (catalog, config) = main_only_config();
    assert!(validate_target_config(&catalog, &config).is_ok());

    let invalid = TargetConfig::new(
        config.domain_id().clone(),
        config.target_set_id().clone(),
        SlotMainStats::new([
            MainStat::AtkPercent,
            MainStat::FlatAtk,
            MainStat::AtkPercent,
            MainStat::PyroDamage,
            MainStat::CritRate,
        ]),
    );
    let errors = validate_target_config(&catalog, &invalid).expect_err("flower ATK% is illegal");
    assert!(
        errors
            .iter()
            .any(|error| error.slot() == Some(Slot::Flower))
    );

    assert!(legal_main_stats(Slot::Flower).contains(&MainStat::FlatHp));
    assert!(!legal_main_stats(Slot::Flower).contains(&MainStat::AtkPercent));
}

#[test]
fn seeded_domain_drops_have_the_approved_set_slot_main_stat_and_extra_rates() {
    let catalog = bundled_catalog().unwrap();
    let domain = &catalog.domains()[0];
    let mut rng = StdRng::seed_from_u64(0x51CE_0001);
    let mut set_counts = [0usize; 2];
    let mut slot_counts = [0usize; 5];
    let mut sands_main_counts = [0usize; 5];
    let mut extra_count = 0usize;

    for _ in 0..100_000 {
        let artifact = sample_domain_artifact(&mut rng, domain);
        let set_index = domain
            .sets()
            .iter()
            .position(|set| set.id() == &artifact.set_id)
            .unwrap();
        set_counts[set_index] += 1;
        slot_counts[artifact.slot.index()] += 1;
        if artifact.slot == Slot::Sands {
            let index = legal_main_stats(Slot::Sands)
                .iter()
                .position(|stat| stat == &artifact.main_stat)
                .unwrap();
            sands_main_counts[index] += 1;
        }

        let claim = sample_domain_claim(&mut rng, domain);
        assert!(!claim.is_empty());
        extra_count += claim.len() - 1;
    }

    assert!((set_counts[0] as f64 / 100_000.0 - 0.5).abs() < 0.01);
    assert!((set_counts[1] as f64 / 100_000.0 - 0.5).abs() < 0.01);
    for count in slot_counts {
        assert!((count as f64 / 100_000.0 - 0.2).abs() < 0.01);
    }
    let sands_total: usize = sands_main_counts.iter().sum();
    assert!(sands_total > 0);
    assert!((sands_main_counts[0] as f64 / sands_total as f64 - 8.0 / 30.0).abs() < 0.025);
    assert!((sands_main_counts[3] as f64 / sands_total as f64 - 3.0 / 30.0).abs() < 0.02);
    assert!((extra_count as f64 / 100_000.0 - 0.065).abs() < 0.005);
}

#[test]
fn fixed_seed_reproduces_domain_claims_and_full_main_stat_run() {
    let (catalog, config) = main_only_config();
    let domain = &catalog.domains()[0];
    let mut first_rng = StdRng::seed_from_u64(42);
    let first = sample_domain_claim(&mut first_rng, domain);
    let mut second_rng = StdRng::seed_from_u64(42);
    let second = sample_domain_claim(&mut second_rng, domain);
    assert_eq!(first, second);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].set_id.as_str(), "viridescent-venerer");
    assert_eq!(first[0].slot, Slot::Sands);
    assert_eq!(first[0].main_stat, MainStat::HpPercent);

    let request = TrialRequest::new(config, 128, Some(42));
    let first_run = run_simulation(request.clone(), &catalog, &CancellationToken::new(), |_| {})
        .expect("request is valid");
    let second_run = run_simulation(request, &catalog, &CancellationToken::new(), |_| {})
        .expect("request is valid");
    assert_eq!(first_run, second_run);
    match first_run {
        SimulationResult::Completed(stats) => {
            assert_eq!(stats.completed_trials(), 128);
            assert_eq!(stats.mean_resin(), 4467.03125);
            assert_eq!(stats.median_resin(), 3420.0);
            assert_eq!(stats.p75_resin(), 5940.0);
            assert!((stats.p90_resin() - 8974.0).abs() < 1e-9);
            assert!(stats.mean_resin() >= RESIN_PER_CLAIM as f64);
        }
        SimulationResult::Canceled { .. } => panic!("fixed run should complete"),
    }
}

#[test]
fn parallel_runs_reproduce_single_threaded_statistics() {
    let (catalog, config) = main_only_config();
    let single = run_simulation(
        TrialRequest::new(config.clone(), 2048, Some(2024)).with_thread_count(1),
        &catalog,
        &CancellationToken::new(),
        |_| {},
    )
    .expect("request is valid");
    let parallel = run_simulation(
        TrialRequest::new(config, 2048, Some(2024)).with_thread_count(4),
        &catalog,
        &CancellationToken::new(),
        |_| {},
    )
    .expect("request is valid");
    assert_eq!(single, parallel);
}

#[test]
fn aggregation_reports_discrete_resin_quantiles_and_mean_uncertainty() {
    let stats = aggregate_claims(&[1, 2, 4, 8]).expect("non-empty samples");

    assert_eq!(stats.completed_trials(), 4);
    assert_eq!(stats.mean_resin(), 75.0);
    assert_eq!(stats.median_resin(), 60.0);
    assert_eq!(stats.p75_resin(), 100.0);
    assert_eq!(stats.p90_resin(), 136.0);
    assert_eq!(stats.mean_claims(), 3.75);
    assert!(stats.standard_error_resin() > 0.0);
}

#[test]
fn canceled_runs_never_publish_completed_statistics() {
    let (catalog, config) = main_only_config();
    let token = CancellationToken::new();
    token.cancel();
    let result = run_simulation(
        TrialRequest::new(config, 10_000, Some(9)),
        &catalog,
        &token,
        |_| {},
    )
    .expect("request is valid");
    assert_eq!(
        result,
        SimulationResult::Canceled {
            completed_trials: 0
        }
    );

    let (catalog, _) = main_only_config();
    let mut app = AppState::new(catalog);
    app.set_trial_count_input("100000000");
    app.start_simulation()
        .expect("default configuration is valid");
    app.cancel_simulation();

    let deadline = Instant::now() + Duration::from_secs(3);
    while app.is_running() && Instant::now() < deadline {
        app.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
    app.poll();

    assert!(
        !app.is_running(),
        "background worker should observe cancellation"
    );
    assert_eq!(app.status(), RunStatus::Canceled);
    assert!(app.last_result().is_none());
}

#[test]
fn app_state_starts_a_headless_background_run_and_exposes_results() {
    let (catalog, _) = main_only_config();
    let mut app = AppState::new(catalog);
    app.set_trial_count_input("32");
    app.set_seed_input("1234");
    app.start_simulation()
        .expect("default configuration is valid");

    let deadline = Instant::now() + Duration::from_secs(3);
    while app.is_running() && Instant::now() < deadline {
        app.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
    app.poll();

    assert!(!app.is_running());
    assert_eq!(app.status(), RunStatus::Completed);
    assert_eq!(app.last_result().unwrap().completed_trials(), 32);
    assert!(app.progress().unwrap().fraction() >= 1.0);
}
