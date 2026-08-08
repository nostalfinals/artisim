use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use artifact_resin_simulator::{
    AppConfigStore, AppState, MAX_TRIAL_COUNT, RunStatus, StartError, Substat, bundled_catalog,
};

fn unique_temp_path(label: &str) -> PathBuf {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after the Unix epoch")
        .as_nanos();
    std::env::temp_dir().join(format!(
        "artifact-resin-simulator-slice6-{label}-{}-{timestamp}",
        std::process::id()
    ))
}

fn remove_path(path: &Path) {
    if path.is_dir() {
        let _ = fs::remove_dir_all(path);
    } else {
        let _ = fs::remove_file(path);
    }
}

fn wait_for_run(app: &mut AppState, timeout: Duration) {
    let deadline = std::time::Instant::now() + timeout;
    while app.is_running() && std::time::Instant::now() < deadline {
        app.poll();
        thread::sleep(Duration::from_millis(2));
    }
    app.poll();
    assert!(!app.is_running(), "background run did not finish in time");
}

#[test]
fn configuration_store_round_trips_and_rejects_corrupt_state_without_startup_failure() {
    let root = unique_temp_path("persistence");
    fs::create_dir_all(&root).unwrap();
    let store = AppConfigStore::new(root.join("configuration.json"));

    let catalog = bundled_catalog().unwrap();
    let mut app = AppState::new(catalog.clone());
    app.set_domain(catalog.domains()[1].id().clone());
    app.set_target_set(catalog.domains()[1].sets()[1].id().clone());
    app.set_strongbox_enabled(true);
    app.set_substat_selected(Substat::CritRate, true);
    app.set_substat_baseline_input(Substat::CritRate, "0.75");
    app.set_trial_count_input("32");
    app.set_seed_input("77");
    let saved = app.persisted_configuration();
    store.save(&saved).unwrap();

    let restored = AppState::new_with_store(catalog.clone(), Some(store.clone()));
    assert_eq!(restored.persisted_configuration(), saved);
    assert!(restored.persistence_error().is_none());
    assert!(root.join("configuration.json").is_file());
    assert!(
        fs::read_dir(&root)
            .unwrap()
            .filter_map(Result::ok)
            .all(|entry| !entry.file_name().to_string_lossy().contains(".tmp-"))
    );

    fs::write(store.path(), "not json").unwrap();
    let fallback = AppState::new_with_store(catalog.clone(), Some(store.clone()));
    assert_eq!(fallback.trial_count_input(), "100000");
    assert!(!fallback.is_substat_selected(Substat::CritRate));
    assert!(fallback.persistence_error().is_some());

    let mut invalid_app = AppState::new(catalog.clone());
    invalid_app.set_off_set_enabled(true);
    invalid_app.set_off_set_substat(1, invalid_app.off_set_substat(0));
    store.save(&invalid_app.persisted_configuration()).unwrap();
    let invalid_fallback = AppState::new_with_store(catalog, Some(store));
    assert!(!invalid_fallback.off_set_enabled());
    assert_eq!(
        invalid_fallback.off_set_slot(),
        artifact_resin_simulator::Slot::Flower
    );
    remove_path(&root);
}

#[test]
fn only_valid_configuration_edits_replace_persisted_state() {
    let root = unique_temp_path("valid-only");
    fs::create_dir_all(&root).unwrap();
    let store = AppConfigStore::new(root.join("configuration.json"));
    let catalog = bundled_catalog().unwrap();
    let mut app = AppState::new_with_store(catalog, Some(store.clone()));
    app.set_trial_count_input("64");
    let valid = app.persisted_configuration();
    assert_eq!(store.load().unwrap(), valid);

    app.set_trial_count_input("not-a-count");
    assert_eq!(store.load().unwrap(), valid);
    remove_path(&root);
}

#[test]
fn configuration_edits_invalidate_completed_results_and_assign_new_job_ids() {
    let mut app = AppState::new(bundled_catalog().unwrap());
    app.set_trial_count_input("4");
    app.set_seed_input("9001");
    app.start_simulation().unwrap();
    wait_for_run(&mut app, Duration::from_secs(3));
    assert_eq!(app.status(), RunStatus::Completed);
    let first_job = app
        .last_result_job_id()
        .expect("completed result has a job id");
    let revision = app.configuration_revision();
    assert!(app.last_result().is_some());

    app.set_seed_input("9002");
    assert!(app.configuration_revision() > revision);
    assert!(app.last_result().is_none());
    assert_eq!(app.status(), RunStatus::Ready);

    app.start_simulation().unwrap();
    wait_for_run(&mut app, Duration::from_secs(3));
    let second_job = app
        .last_result_job_id()
        .expect("second result has a job id");
    assert_ne!(first_job, second_job);
    assert_eq!(app.status(), RunStatus::Completed);
}

#[test]
fn edited_running_job_is_discarded_before_a_restart_can_publish_results() {
    let mut app = AppState::new(bundled_catalog().unwrap());
    app.set_trial_count_input(MAX_TRIAL_COUNT.to_string());
    app.set_seed_input("123");
    app.start_simulation().unwrap();
    let first_job = app.active_job_id().expect("job is running");
    app.set_seed_input("456");
    assert!(!app.running_configuration_is_current());
    app.cancel_simulation();
    wait_for_run(&mut app, Duration::from_secs(3));
    assert_eq!(app.status(), RunStatus::Ready);
    assert!(app.last_result().is_none());
    assert!(app.last_result_job_id().is_none());

    app.set_trial_count_input("4");
    app.start_simulation().unwrap();
    let second_job = app.active_job_id().expect("replacement job is running");
    assert_ne!(second_job, first_job);
    wait_for_run(&mut app, Duration::from_secs(3));
    assert_eq!(app.status(), RunStatus::Completed);
    assert_eq!(app.last_result_job_id(), Some(second_job));
}

#[test]
fn trial_count_has_a_bounded_desktop_input() {
    let mut app = AppState::new(bundled_catalog().unwrap());
    app.set_trial_count_input((MAX_TRIAL_COUNT + 1).to_string());
    assert_eq!(
        app.start_simulation().unwrap_err(),
        StartError::TrialCountOutOfRange {
            maximum: MAX_TRIAL_COUNT
        }
    );
}
