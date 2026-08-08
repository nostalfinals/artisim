use std::collections::{BTreeMap, HashMap, HashSet};
use std::env;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::blocking::{Client, Response};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::catalog::{ArtifactDomain, ArtifactSet, Catalog, CatalogError, bundled_catalog};

pub const DEFAULT_CATALOG_API_BASE_URL: &str = "https://genshin-db-api.vercel.app/api/v5";
const CACHE_SCHEMA_VERSION: u32 = 1;
const CACHE_FILE_NAME: &str = "catalog-cache.json";
const HIGHEST_DOMAIN_LEVEL: u16 = 90;
const RESOURCE_QUERY: &str = "?query=names&matchCategories=true&verboseCategories=true&queryLanguages=Chinese&resultLanguage=Chinese";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CatalogOrigin {
    Bundled,
    Cached,
    Online,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CatalogMetadata {
    origin: CatalogOrigin,
    updated_at: Option<u64>,
}

impl CatalogMetadata {
    pub const fn bundled() -> Self {
        Self {
            origin: CatalogOrigin::Bundled,
            updated_at: None,
        }
    }

    pub const fn cached(updated_at: u64) -> Self {
        Self {
            origin: CatalogOrigin::Cached,
            updated_at: Some(updated_at),
        }
    }

    pub const fn online(updated_at: u64) -> Self {
        Self {
            origin: CatalogOrigin::Online,
            updated_at: Some(updated_at),
        }
    }

    pub const fn origin(self) -> CatalogOrigin {
        self.origin
    }

    pub const fn updated_at(self) -> Option<u64> {
        self.updated_at
    }
}

#[derive(Clone, Debug)]
pub struct LoadedCatalog {
    catalog: Catalog,
    metadata: CatalogMetadata,
}

impl LoadedCatalog {
    pub fn new(catalog: Catalog, metadata: CatalogMetadata) -> Self {
        Self { catalog, metadata }
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    pub const fn metadata(&self) -> CatalogMetadata {
        self.metadata
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CatalogResource {
    Domains,
    Artifacts,
}

impl CatalogResource {
    const fn path(self) -> &'static str {
        match self {
            Self::Domains => "domains",
            Self::Artifacts => "artifacts",
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Domains => "domains",
            Self::Artifacts => "artifacts",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CatalogCacheError {
    Missing,
    Io(String),
    InvalidJson,
    UnsupportedVersion,
    InvalidCatalog(CatalogError),
}

impl fmt::Display for CatalogCacheError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => formatter.write_str("catalog cache is missing"),
            Self::Io(message) => write!(formatter, "catalog cache I/O failed: {message}"),
            Self::InvalidJson => formatter.write_str("catalog cache JSON is invalid"),
            Self::UnsupportedVersion => formatter.write_str("catalog cache version is unsupported"),
            Self::InvalidCatalog(error) => write!(formatter, "catalog cache is invalid: {error:?}"),
        }
    }
}

impl std::error::Error for CatalogCacheError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CatalogRefreshError {
    ClientConfiguration(String),
    Http {
        resource: CatalogResource,
        message: String,
    },
    InvalidResponse {
        resource: CatalogResource,
        message: String,
    },
    InvalidCatalog(String),
    Cache(CatalogCacheError),
}

impl fmt::Display for CatalogRefreshError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ClientConfiguration(message) => {
                write!(formatter, "HTTP client configuration failed: {message}")
            }
            Self::Http { resource, message } => {
                write!(formatter, "{} request failed: {message}", resource.label())
            }
            Self::InvalidResponse { resource, message } => {
                write!(
                    formatter,
                    "{} response is invalid: {message}",
                    resource.label()
                )
            }
            Self::InvalidCatalog(message) => write!(formatter, "catalog is invalid: {message}"),
            Self::Cache(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for CatalogRefreshError {}

impl From<CatalogCacheError> for CatalogRefreshError {
    fn from(value: CatalogCacheError) -> Self {
        Self::Cache(value)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AppDataDirError {
    EmptyApplicationName,
    MissingBaseDirectory,
}

impl fmt::Display for AppDataDirError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyApplicationName => formatter.write_str("application name cannot be empty"),
            Self::MissingBaseDirectory => {
                formatter.write_str("no conventional application data directory is available")
            }
        }
    }
}

impl std::error::Error for AppDataDirError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CatalogCache {
    path: PathBuf,
}

impl CatalogCache {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn for_current_user() -> Result<Self, AppDataDirError> {
        Ok(Self::new(
            application_data_dir("artifact-resin-simulator")?.join(CACHE_FILE_NAME),
        ))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Result<CachedCatalog, CatalogCacheError> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(CatalogCacheError::Missing);
            }
            Err(error) => return Err(CatalogCacheError::Io(error.to_string())),
        };
        let envelope: CacheEnvelope =
            serde_json::from_str(&text).map_err(|_| CatalogCacheError::InvalidJson)?;
        if envelope.schema_version != CACHE_SCHEMA_VERSION {
            return Err(CatalogCacheError::UnsupportedVersion);
        }
        envelope
            .catalog
            .validate()
            .map_err(CatalogCacheError::InvalidCatalog)?;
        Ok(CachedCatalog {
            catalog: envelope.catalog,
            updated_at: envelope.updated_at,
        })
    }

    pub fn save(&self, catalog: &Catalog) -> Result<u64, CatalogCacheError> {
        let updated_at = unix_timestamp_now();
        self.save_with_timestamp(catalog, updated_at)?;
        Ok(updated_at)
    }

    pub fn save_with_timestamp(
        &self,
        catalog: &Catalog,
        updated_at: u64,
    ) -> Result<(), CatalogCacheError> {
        catalog
            .validate()
            .map_err(CatalogCacheError::InvalidCatalog)?;
        let envelope = CacheEnvelope {
            schema_version: CACHE_SCHEMA_VERSION,
            updated_at,
            catalog: catalog.clone(),
        };
        let serialized = serde_json::to_vec_pretty(&envelope)
            .map_err(|error| CatalogCacheError::Io(error.to_string()))?;

        if let Some(parent) = self
            .path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent).map_err(|error| CatalogCacheError::Io(error.to_string()))?;
        }

        let temporary_path = temporary_cache_path(&self.path);
        let write_result = (|| {
            let mut file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&temporary_path)
                .map_err(|error| CatalogCacheError::Io(error.to_string()))?;
            file.write_all(&serialized)
                .map_err(|error| CatalogCacheError::Io(error.to_string()))?;
            file.sync_all()
                .map_err(|error| CatalogCacheError::Io(error.to_string()))?;
            replace_cache_file(&temporary_path, &self.path)
        })();
        if write_result.is_err() {
            let _ = fs::remove_file(&temporary_path);
        }
        write_result
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CachedCatalog {
    catalog: Catalog,
    updated_at: u64,
}

impl CachedCatalog {
    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    pub const fn updated_at(&self) -> u64 {
        self.updated_at
    }
}

#[derive(Serialize, Deserialize)]
struct CacheEnvelope {
    #[serde(alias = "version")]
    schema_version: u32,
    updated_at: u64,
    catalog: Catalog,
}

pub fn load_catalog_or_bundled(
    cache: Option<&CatalogCache>,
) -> Result<LoadedCatalog, CatalogError> {
    if let Some(cache) = cache
        && let Ok(cached) = cache.load()
    {
        return Ok(LoadedCatalog::new(
            cached.catalog,
            CatalogMetadata::cached(cached.updated_at),
        ));
    }

    Ok(LoadedCatalog::new(
        bundled_catalog()?,
        CatalogMetadata::bundled(),
    ))
}

pub fn load_default_catalog() -> Result<LoadedCatalog, CatalogError> {
    let cache = CatalogCache::for_current_user().ok();
    load_catalog_or_bundled(cache.as_ref())
}

pub fn application_data_dir(application_name: &str) -> Result<PathBuf, AppDataDirError> {
    if application_name.trim().is_empty() {
        return Err(AppDataDirError::EmptyApplicationName);
    }

    #[cfg(target_os = "windows")]
    let base_directory = conventional_env_path("APPDATA").or_else(|| {
        conventional_env_path("USERPROFILE").map(|path| path.join("AppData").join("Roaming"))
    });

    #[cfg(target_os = "macos")]
    let base_directory =
        conventional_env_path("HOME").map(|path| path.join("Library").join("Application Support"));

    #[cfg(all(unix, not(target_os = "macos")))]
    let base_directory = conventional_env_path("XDG_DATA_HOME")
        .or_else(|| conventional_env_path("HOME").map(|path| path.join(".local").join("share")));

    base_directory
        .map(|path| path.join(application_name))
        .ok_or(AppDataDirError::MissingBaseDirectory)
}

fn conventional_env_path(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty() && path.is_absolute())
}

#[derive(Clone, Debug)]
pub struct CatalogRefreshConfig {
    base_url: String,
    connect_timeout: Duration,
    request_timeout: Duration,
}

impl CatalogRefreshConfig {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            connect_timeout: Duration::from_secs(5),
            request_timeout: Duration::from_secs(15),
        }
    }

    pub fn with_timeouts(mut self, connect_timeout: Duration, request_timeout: Duration) -> Self {
        self.connect_timeout = nonzero_timeout(connect_timeout);
        self.request_timeout = nonzero_timeout(request_timeout);
        self
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub const fn connect_timeout(&self) -> Duration {
        self.connect_timeout
    }

    pub const fn request_timeout(&self) -> Duration {
        self.request_timeout
    }
}

impl Default for CatalogRefreshConfig {
    fn default() -> Self {
        Self::new(DEFAULT_CATALOG_API_BASE_URL)
    }
}

pub struct CatalogRefresher {
    config: CatalogRefreshConfig,
    client: Client,
}

impl CatalogRefresher {
    pub fn new(config: CatalogRefreshConfig) -> Result<Self, CatalogRefreshError> {
        if config.base_url.trim().is_empty() {
            return Err(CatalogRefreshError::ClientConfiguration(
                "base URL is empty".to_string(),
            ));
        }
        let client = Client::builder()
            .connect_timeout(config.connect_timeout)
            .timeout(config.request_timeout)
            .build()
            .map_err(|error| CatalogRefreshError::ClientConfiguration(error.to_string()))?;
        Ok(Self { config, client })
    }

    pub fn refresh(&self) -> Result<Catalog, CatalogRefreshError> {
        let domains = self.fetch(CatalogResource::Domains)?;
        let artifacts = self.fetch(CatalogResource::Artifacts)?;
        normalize_remote_catalog(&domains, &artifacts)
    }

    fn fetch(&self, resource: CatalogResource) -> Result<String, CatalogRefreshError> {
        let url = format!(
            "{}/{}{}",
            self.config.base_url.trim_end_matches('/'),
            resource.path(),
            RESOURCE_QUERY
        );
        let response = self
            .client
            .get(url)
            .send()
            .map_err(|error| CatalogRefreshError::Http {
                resource,
                message: error.to_string(),
            })?;
        let response = require_success(response, resource)?;
        response.text().map_err(|error| CatalogRefreshError::Http {
            resource,
            message: error.to_string(),
        })
    }
}

fn require_success(
    response: Response,
    resource: CatalogResource,
) -> Result<Response, CatalogRefreshError> {
    let status = response.status();
    if status.is_success() {
        Ok(response)
    } else {
        Err(CatalogRefreshError::Http {
            resource,
            message: format!("HTTP status {}", status.as_u16()),
        })
    }
}

pub fn parse_remote_catalog(
    domains_json: &str,
    artifacts_json: &str,
) -> Result<Catalog, CatalogRefreshError> {
    normalize_remote_catalog(domains_json, artifacts_json)
}

pub fn normalize_remote_catalog(
    domains_json: &str,
    artifacts_json: &str,
) -> Result<Catalog, CatalogRefreshError> {
    let domain_values = parse_records(domains_json, CatalogResource::Domains)?;
    let artifact_values = parse_records(artifacts_json, CatalogResource::Artifacts)?;
    let domains: Vec<UpstreamDomain> = domain_values
        .into_iter()
        .map(serde_json::from_value)
        .collect::<Result<_, _>>()
        .map_err(|error| CatalogRefreshError::InvalidResponse {
            resource: CatalogResource::Domains,
            message: error.to_string(),
        })?;
    let artifacts: Vec<UpstreamArtifact> = artifact_values
        .into_iter()
        .map(serde_json::from_value)
        .collect::<Result<_, _>>()
        .map_err(|error| CatalogRefreshError::InvalidResponse {
            resource: CatalogResource::Artifacts,
            message: error.to_string(),
        })?;

    let artifact_index = index_artifacts(artifacts)?;
    let mut stages_by_entrance: BTreeMap<String, EntranceStages> = BTreeMap::new();
    for domain in domains {
        let Some(parsed) = domain.artifact_stages() else {
            continue;
        };
        let entrance = stages_by_entrance
            .entry(parsed.entrance_id)
            .or_insert_with(|| EntranceStages {
                entrance_name: parsed.entrance_name.clone(),
                stages: Vec::new(),
                malformed: false,
            });
        if entrance.entrance_name != parsed.entrance_name {
            entrance.malformed = true;
        }
        entrance.malformed |= parsed.malformed;
        entrance.stages.extend(parsed.stages);
    }

    let mut normalized_domains = Vec::new();
    for (entrance_id, entrance) in stages_by_entrance {
        if entrance.malformed {
            continue;
        }
        let Some(entrance_name) = entrance.entrance_name else {
            continue;
        };
        let stages = entrance.stages;
        let Some(highest_level) = stages.iter().map(|stage| stage.recommended_level).max() else {
            continue;
        };
        let highest_stages: Vec<&DomainStage> = stages
            .iter()
            .filter(|stage| stage.recommended_level == highest_level)
            .collect();
        if highest_level != HIGHEST_DOMAIN_LEVEL || highest_stages.len() != 1 {
            continue;
        }
        let stage = highest_stages[0];
        let mut reward_ids = HashSet::new();
        let mut artifact_ids = HashSet::new();
        let mut sets = Vec::new();
        let mut relationship_is_valid = true;
        for reward in stage.rewards.iter().filter(|reward| reward.is_five_star()) {
            let Some(set_id) = reward.id.as_ref().and_then(value_to_id) else {
                relationship_is_valid = false;
                break;
            };
            if !reward_ids.insert(set_id.clone()) {
                relationship_is_valid = false;
                break;
            }
            let artifact = artifact_index.by_id.get(&set_id).or_else(|| {
                reward
                    .name
                    .as_deref()
                    .and_then(|name| artifact_index.by_name.get(name.trim()))
                    .and_then(|id| artifact_index.by_id.get(id))
            });
            let Some(artifact) = artifact else {
                relationship_is_valid = false;
                break;
            };
            if reward
                .name
                .as_deref()
                .is_some_and(|name| !name.trim().is_empty() && name.trim() != artifact.name)
                || !artifact_ids.insert(artifact.id.clone())
            {
                relationship_is_valid = false;
                break;
            }
            sets.push(ArtifactSet::new(artifact.id.clone(), artifact.name.clone()));
        }
        if !relationship_is_valid || sets.len() != 2 {
            continue;
        }

        let domain =
            ArtifactDomain::new(entrance_id, entrance_name, [sets.remove(0), sets.remove(0)]);
        normalized_domains.push(domain);
    }

    Catalog::new(normalized_domains)
        .map_err(|error| CatalogRefreshError::InvalidCatalog(format!("{error:?}")))
}

fn index_artifacts(artifacts: Vec<UpstreamArtifact>) -> Result<ArtifactIndex, CatalogRefreshError> {
    let mut by_id = HashMap::new();
    let mut by_name = HashMap::new();
    for artifact in artifacts {
        let Some(id) = artifact.id.as_ref().and_then(value_to_id) else {
            return Err(CatalogRefreshError::InvalidResponse {
                resource: CatalogResource::Artifacts,
                message: "artifact record has no stable id".to_string(),
            });
        };
        let Some(name) = artifact.name.as_deref().and_then(nonempty_text) else {
            return Err(CatalogRefreshError::InvalidResponse {
                resource: CatalogResource::Artifacts,
                message: "artifact record has no Chinese name".to_string(),
            });
        };
        if by_id.contains_key(&id) {
            return Err(CatalogRefreshError::InvalidResponse {
                resource: CatalogResource::Artifacts,
                message: format!("duplicate artifact id {id}"),
            });
        }
        if artifact
            .rarity_list
            .as_ref()
            .is_some_and(rarity_contains_five)
        {
            if by_name.insert(name.clone(), id.clone()).is_some() {
                return Err(CatalogRefreshError::InvalidResponse {
                    resource: CatalogResource::Artifacts,
                    message: format!("duplicate artifact name {name}"),
                });
            }
            by_id.insert(id.clone(), IndexedArtifact { id, name });
        }
    }
    Ok(ArtifactIndex { by_id, by_name })
}

fn parse_records(json: &str, resource: CatalogResource) -> Result<Vec<Value>, CatalogRefreshError> {
    let value: Value =
        serde_json::from_str(json).map_err(|error| CatalogRefreshError::InvalidResponse {
            resource,
            message: error.to_string(),
        })?;
    extract_records(value, resource).ok_or_else(|| CatalogRefreshError::InvalidResponse {
        resource,
        message: "response does not contain a record collection".to_string(),
    })
}

fn extract_records(value: Value, resource: CatalogResource) -> Option<Vec<Value>> {
    match value {
        Value::Array(records) => Some(records),
        Value::Object(mut object) => {
            let keys = match resource {
                CatalogResource::Domains => ["result", "data", "domains"],
                CatalogResource::Artifacts => ["result", "data", "artifacts"],
            };
            for key in keys {
                if let Some(nested) = object.remove(key)
                    && let Some(records) = extract_records(nested, resource)
                {
                    return Some(records);
                }
            }
            let looks_like_record = match resource {
                CatalogResource::Domains => {
                    object.contains_key("entranceId")
                        || object.contains_key("entrance_id")
                        || object.contains_key("rewardPreview")
                        || object.contains_key("rewardpreview")
                        || object.contains_key("domainType")
                }
                CatalogResource::Artifacts => {
                    object.contains_key("rarityList")
                        || object.contains_key("rarity_list")
                        || (object.contains_key("id") && object.contains_key("name"))
                }
            };
            looks_like_record.then_some(vec![Value::Object(object)])
        }
        _ => None,
    }
}

#[derive(Clone, Debug)]
struct ArtifactIndex {
    by_id: HashMap<String, IndexedArtifact>,
    by_name: HashMap<String, String>,
}

#[derive(Clone, Debug)]
struct IndexedArtifact {
    id: String,
    name: String,
}

#[derive(Clone, Debug, Deserialize)]
struct UpstreamDomain {
    #[serde(default)]
    id: Option<Value>,
    #[serde(default)]
    name: Option<String>,
    #[serde(
        rename = "entranceId",
        alias = "entrance_id",
        alias = "entranceid",
        default
    )]
    entrance_id: Option<Value>,
    #[serde(
        rename = "entranceName",
        alias = "entrance_name",
        alias = "entrancename",
        default
    )]
    entrance_name: Option<String>,
    #[serde(rename = "domainType", alias = "domain_type", alias = "type", default)]
    domain_type: Option<String>,
    #[serde(rename = "domainText", alias = "domain_text", default)]
    domain_text: Option<String>,
    #[serde(
        rename = "recommendedLevel",
        alias = "recommended_level",
        alias = "recommendedlevel",
        default
    )]
    recommended_level: Option<u16>,
    #[serde(
        rename = "rewardPreview",
        alias = "reward_preview",
        alias = "rewardpreview",
        alias = "rewards",
        default
    )]
    reward_preview: Option<Vec<UpstreamReward>>,
    #[serde(default)]
    stages: Option<Vec<UpstreamStage>>,
}

impl UpstreamDomain {
    fn artifact_stages(&self) -> Option<ParsedDomainStages> {
        if !is_artifact_domain(self.domain_type.as_deref(), self.domain_text.as_deref()) {
            return None;
        }

        let nested = self.stages.is_some();
        // A flat API record's id/name identify the stage, not its entrance. Only
        // nested records may inherit the parent identity as their entrance.
        let entrance_id = if nested {
            self.entrance_id
                .as_ref()
                .or(self.id.as_ref())
                .and_then(value_to_id)
        } else {
            self.entrance_id.as_ref().and_then(value_to_id)
        }?;
        let entrance_name = if nested {
            self.entrance_name
                .as_deref()
                .or(self.name.as_deref())
                .and_then(nonempty_text)
        } else {
            self.entrance_name.as_deref().and_then(nonempty_text)
        };
        let mut parsed = ParsedDomainStages {
            entrance_id,
            entrance_name,
            stages: Vec::new(),
            malformed: false,
        };
        parsed.malformed |= parsed.entrance_name.is_none();

        match &self.stages {
            Some(stages) => {
                if stages.is_empty() {
                    parsed.malformed = true;
                }
                for stage in stages {
                    let stage_id = stage
                        .id
                        .as_ref()
                        .and_then(value_to_id)
                        .or_else(|| stage.name.as_deref().and_then(nonempty_text));
                    let recommended_level = stage.recommended_level.or(self.recommended_level);
                    let rewards = stage
                        .reward_preview
                        .clone()
                        .or_else(|| self.reward_preview.clone());
                    let Some(stage_id) = stage_id else {
                        parsed.malformed = true;
                        continue;
                    };
                    let Some(recommended_level) = recommended_level else {
                        parsed.malformed = true;
                        continue;
                    };
                    let Some(rewards) = rewards else {
                        parsed.malformed = true;
                        continue;
                    };
                    parsed.stages.push(DomainStage {
                        stage_id,
                        recommended_level,
                        rewards,
                    });
                }
            }
            None => {
                let stage_id = self
                    .id
                    .as_ref()
                    .and_then(value_to_id)
                    .or_else(|| self.name.as_deref().and_then(nonempty_text));
                let Some(recommended_level) = self.recommended_level else {
                    parsed.malformed = true;
                    return Some(parsed);
                };
                let Some(rewards) = self.reward_preview.clone() else {
                    parsed.malformed = true;
                    return Some(parsed);
                };
                let Some(stage_id) = stage_id else {
                    parsed.malformed = true;
                    return Some(parsed);
                };
                parsed.stages.push(DomainStage {
                    stage_id,
                    recommended_level,
                    rewards,
                });
            }
        }
        Some(parsed)
    }
}

#[derive(Clone, Debug, Deserialize)]
struct UpstreamStage {
    #[serde(default)]
    id: Option<Value>,
    #[serde(default)]
    name: Option<String>,
    #[serde(
        rename = "recommendedLevel",
        alias = "recommended_level",
        alias = "recommendedlevel",
        default
    )]
    recommended_level: Option<u16>,
    #[serde(
        rename = "rewardPreview",
        alias = "reward_preview",
        alias = "rewardpreview",
        alias = "rewards",
        default
    )]
    reward_preview: Option<Vec<UpstreamReward>>,
}

#[derive(Clone, Debug, Deserialize)]
struct UpstreamReward {
    #[serde(default)]
    id: Option<Value>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    rarity: Option<Value>,
}

impl UpstreamReward {
    fn is_five_star(&self) -> bool {
        self.rarity.as_ref().is_some_and(rarity_contains_five)
    }
}

#[derive(Clone, Debug, Deserialize)]
struct UpstreamArtifact {
    #[serde(default)]
    id: Option<Value>,
    #[serde(default)]
    name: Option<String>,
    #[serde(
        rename = "rarityList",
        alias = "rarity_list",
        alias = "rarity",
        default
    )]
    rarity_list: Option<Value>,
}

#[derive(Clone, Debug)]
struct ParsedDomainStages {
    entrance_id: String,
    entrance_name: Option<String>,
    stages: Vec<DomainStage>,
    malformed: bool,
}

#[derive(Clone, Debug)]
struct EntranceStages {
    entrance_name: Option<String>,
    stages: Vec<DomainStage>,
    malformed: bool,
}

#[derive(Clone, Debug)]
struct DomainStage {
    #[allow(dead_code)]
    stage_id: String,
    recommended_level: u16,
    rewards: Vec<UpstreamReward>,
}

fn is_artifact_domain(domain_type: Option<&str>, domain_text: Option<&str>) -> bool {
    let type_matches = domain_type.is_some_and(|value| {
        let normalized = value.trim().to_ascii_lowercase();
        matches!(
            normalized.as_str(),
            "ui_abyssus_relic" | "artifact" | "artifacts" | "relic"
        )
    });
    let text_matches = domain_text.is_some_and(|value| value.trim() == "圣遗物");
    type_matches || text_matches
}

fn rarity_contains_five(value: &Value) -> bool {
    match value {
        Value::Number(number) => number.as_u64() == Some(5),
        Value::String(text) => text.trim() == "5",
        Value::Array(values) => values.iter().any(rarity_contains_five),
        _ => false,
    }
}

fn nonempty_text(text: &str) -> Option<String> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn value_to_id(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => {
            let text = text.trim();
            (!text.is_empty()).then(|| text.to_string())
        }
        Value::Number(number) => number
            .as_i64()
            .map(|number| number.to_string())
            .or_else(|| number.as_u64().map(|number| number.to_string())),
        _ => None,
    }
}

fn nonzero_timeout(timeout: Duration) -> Duration {
    if timeout.is_zero() {
        Duration::from_millis(1)
    } else {
        timeout
    }
}

fn temporary_cache_path(path: &Path) -> PathBuf {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("catalog-cache.json");
    path.with_file_name(format!(
        ".{file_name}.tmp-{}-{timestamp}",
        std::process::id()
    ))
}

fn replace_cache_file(temporary_path: &Path, destination: &Path) -> Result<(), CatalogCacheError> {
    match fs::rename(temporary_path, destination) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            // Unix rename replaces atomically. Windows rejects that replacement, so
            // retain the same temporary-file protocol and retry after removing the old
            // destination on that platform.
            fs::remove_file(destination)
                .map_err(|remove_error| CatalogCacheError::Io(remove_error.to_string()))?;
            fs::rename(temporary_path, destination)
                .map_err(|rename_error| CatalogCacheError::Io(rename_error.to_string()))
        }
        Err(error) => Err(CatalogCacheError::Io(error.to_string())),
    }
}

fn unix_timestamp_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_catalog_round_trips_through_cache_envelope() {
        let catalog = bundled_catalog().unwrap();
        let envelope = CacheEnvelope {
            schema_version: CACHE_SCHEMA_VERSION,
            updated_at: 42,
            catalog,
        };
        let json = serde_json::to_string(&envelope).unwrap();
        let decoded: CacheEnvelope = serde_json::from_str(&json).unwrap();
        decoded.catalog.validate().unwrap();
        assert_eq!(decoded.updated_at, 42);
    }
}
