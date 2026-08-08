use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use artifact_resin_simulator::{
    AppState, CatalogCache, CatalogOrigin, CatalogRefreshConfig, CatalogRefreshState,
    CatalogRefresher, CatalogResource, bundled_catalog, load_catalog_or_bundled,
    parse_remote_catalog,
};

const DOMAINS: &str = include_str!("fixtures/slice5/domains-valid.json");
const ARTIFACTS: &str = include_str!("fixtures/slice5/artifacts-valid.json");

fn fixture_catalog() -> artifact_resin_simulator::Catalog {
    parse_remote_catalog(DOMAINS, ARTIFACTS).expect("remote fixtures are valid")
}

fn unique_temp_path(label: &str) -> PathBuf {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "artifact-resin-simulator-{label}-{}-{timestamp}",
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

struct MockServer {
    base_url: String,
    address: std::net::SocketAddr,
    _worker: JoinHandle<()>,
}

impl MockServer {
    fn new(domains: &'static str, artifacts: &'static str, delay: Duration, status: u16) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let address = listener.local_addr().unwrap();
        let worker = thread::spawn(move || {
            for _ in 0..2 {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let request = read_request(&mut stream);
                if request.is_empty() {
                    return;
                }
                if !delay.is_zero() {
                    thread::sleep(delay);
                }
                let body = if request.starts_with("GET /artifacts") {
                    artifacts
                } else {
                    domains
                };
                let reason = if status == 200 { "OK" } else { "Error" };
                let response = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        Self {
            base_url: format!("http://{address}"),
            address,
            _worker: worker,
        }
    }

    fn config(&self, timeout: Duration) -> CatalogRefreshConfig {
        CatalogRefreshConfig::new(&self.base_url).with_timeouts(timeout, timeout)
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        let _ = TcpStream::connect(self.address);
    }
}

fn read_request(stream: &mut TcpStream) -> String {
    let mut bytes = Vec::new();
    let mut buffer = [0; 512];
    loop {
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(count) => {
                bytes.extend_from_slice(&buffer[..count]);
                if bytes.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[test]
fn catalog_normalization_selects_highest_stage_and_validates_two_five_star_sets() {
    let catalog = fixture_catalog();
    assert_eq!(catalog.domains().len(), 1);
    let domain = &catalog.domains()[0];
    assert_eq!(domain.id().as_str(), "77");
    assert_eq!(domain.name_zh(), "测试秘境");
    assert_eq!(domain.recommended_level(), 90);
    assert_eq!(domain.sets()[0].id().as_str(), "101");
    assert_eq!(domain.sets()[0].name_zh(), "测试套装甲");
    assert_eq!(domain.sets()[1].id().as_str(), "102");
}

#[test]
fn catalog_normalization_accepts_api_envelopes_and_rejects_incomplete_or_duplicate_highest_records()
{
    let domains = format!(r#"{{"result":{DOMAINS}}}"#);
    let artifacts = format!(r#"{{"data":{ARTIFACTS}}}"#);
    assert_eq!(
        parse_remote_catalog(&domains, &artifacts)
            .unwrap()
            .domains()
            .len(),
        1
    );

    let incomplete = DOMAINS.replace(
        r#"{"id": 102, "name": "测试套装乙", "rarity": 5}"#,
        r#"{"id": 103, "name": "四星套装", "rarity": 4}"#,
    );
    assert!(parse_remote_catalog(&incomplete, ARTIFACTS).is_err());

    let mut duplicate_records: Vec<serde_json::Value> = serde_json::from_str(DOMAINS).unwrap();
    duplicate_records.push(duplicate_records[1].clone());
    let duplicate_highest = serde_json::to_string(&duplicate_records).unwrap();
    assert!(parse_remote_catalog(&duplicate_highest, ARTIFACTS).is_err());

    let malformed = parse_remote_catalog("{not json", ARTIFACTS).expect_err("schema error");
    assert!(matches!(
        malformed,
        artifact_resin_simulator::CatalogRefreshError::InvalidResponse {
            resource: CatalogResource::Domains,
            ..
        }
    ));
}

#[test]
fn cache_loads_valid_envelopes_and_falls_back_for_missing_corrupt_or_incompatible_files() {
    let root = unique_temp_path("cache-fallback");
    fs::create_dir_all(&root).unwrap();
    let path = root.join("catalog-cache.json");
    let cache = CatalogCache::new(&path);
    let catalog = fixture_catalog();

    assert!(cache.load().is_err());
    cache.save_with_timestamp(&catalog, 1234).unwrap();
    let loaded = cache.load().unwrap();
    assert_eq!(loaded.updated_at(), 1234);
    assert_eq!(loaded.catalog(), &catalog);

    fs::write(&path, "not json").unwrap();
    let fallback = load_catalog_or_bundled(Some(&cache)).unwrap();
    assert_eq!(fallback.metadata().origin(), CatalogOrigin::Bundled);

    let bundled = bundled_catalog().unwrap();
    let incompatible = serde_json::json!({
        "schema_version": 999,
        "updated_at": 99,
        "catalog": bundled,
    });
    fs::write(&path, serde_json::to_vec(&incompatible).unwrap()).unwrap();
    assert!(matches!(
        cache.load(),
        Err(artifact_resin_simulator::CatalogCacheError::UnsupportedVersion)
    ));
    assert_eq!(
        load_catalog_or_bundled(Some(&cache))
            .unwrap()
            .metadata()
            .origin(),
        CatalogOrigin::Bundled
    );
    remove_path(&root);
}

#[test]
fn cache_replaces_atomically_and_invalid_refresh_preserves_last_valid_cache() {
    let root = unique_temp_path("cache-atomic");
    fs::create_dir_all(&root).unwrap();
    let path = root.join("catalog-cache.json");
    let cache = CatalogCache::new(&path);
    let catalog = fixture_catalog();
    cache.save_with_timestamp(&catalog, 1).unwrap();
    cache
        .save_with_timestamp(&bundled_catalog().unwrap(), 2)
        .unwrap();
    assert_eq!(cache.load().unwrap().updated_at(), 2);
    assert!(
        fs::read_dir(&root)
            .unwrap()
            .filter_map(Result::ok)
            .all(|entry| entry.file_name() != ".catalog-cache.json.tmp")
    );

    let server = MockServer::new("not json", "not json", Duration::ZERO, 200);
    let refresher = CatalogRefresher::new(server.config(Duration::from_secs(1))).unwrap();
    assert!(refresher.refresh().is_err());
    assert_eq!(cache.load().unwrap().updated_at(), 2);
    remove_path(&root);
}

#[test]
fn refresh_fetches_both_resources_without_live_service_dependency() {
    let server = MockServer::new(DOMAINS, ARTIFACTS, Duration::ZERO, 200);
    let refresher = CatalogRefresher::new(server.config(Duration::from_secs(2))).unwrap();
    let catalog = refresher.refresh().expect("mock response is valid");
    assert_eq!(catalog.domains()[0].sets()[1].name_zh(), "测试套装乙");
}

#[test]
fn refresh_has_finite_timeout_and_reports_http_failure() {
    let server = MockServer::new(DOMAINS, ARTIFACTS, Duration::from_millis(150), 200);
    let refresher = CatalogRefresher::new(server.config(Duration::from_millis(25))).unwrap();
    let started = Instant::now();
    let error = refresher
        .refresh()
        .expect_err("delayed response must time out");
    assert!(started.elapsed() < Duration::from_secs(1));
    assert!(matches!(
        error,
        artifact_resin_simulator::CatalogRefreshError::Http {
            resource: CatalogResource::Domains,
            ..
        }
    ));

    let status_server = MockServer::new(DOMAINS, ARTIFACTS, Duration::ZERO, 503);
    let refresher = CatalogRefresher::new(status_server.config(Duration::from_secs(1))).unwrap();
    assert!(matches!(
        refresher.refresh(),
        Err(artifact_resin_simulator::CatalogRefreshError::Http {
            resource: CatalogResource::Domains,
            ..
        })
    ));
}

#[test]
fn app_refresh_runs_in_background_and_keeps_existing_catalog_until_success() {
    let root = unique_temp_path("refresh-app");
    fs::create_dir_all(&root).unwrap();
    let cache = CatalogCache::new(root.join("catalog-cache.json"));
    let server = MockServer::new(DOMAINS, ARTIFACTS, Duration::from_millis(80), 200);
    let mut app = AppState::new(bundled_catalog().unwrap());
    assert_eq!(app.catalog_origin(), CatalogOrigin::Bundled);
    app.start_catalog_refresh_with(server.config(Duration::from_secs(2)), cache.clone())
        .expect("refresh starts");
    assert_eq!(app.catalog_refresh_state(), CatalogRefreshState::Running);
    assert_eq!(app.catalog_origin(), CatalogOrigin::Bundled);

    let deadline = Instant::now() + Duration::from_secs(2);
    while app.is_catalog_refreshing() && Instant::now() < deadline {
        app.poll();
        thread::sleep(Duration::from_millis(2));
    }
    app.poll();
    assert_eq!(app.catalog_refresh_state(), CatalogRefreshState::Succeeded);
    assert_eq!(app.catalog_origin(), CatalogOrigin::Online);
    assert_eq!(app.catalog().domains().len(), 1);
    assert_eq!(
        cache.load().unwrap().updated_at(),
        app.catalog_updated_at().unwrap()
    );
    remove_path(&root);
}
