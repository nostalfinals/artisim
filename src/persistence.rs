use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
#[cfg(windows)]
use std::iter::once;
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::catalog::{ArtifactSetId, DomainId};
use crate::catalog_refresh::{AppDataDirError, application_data_dir};
use crate::config::{MainStat, Slot, SlotMainStats};
use crate::substats::Substat;

const CONFIG_SCHEMA_VERSION: u32 = 1;
pub const CONFIG_FILE_NAME: &str = "configuration.json";

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AppConfigError {
    Missing,
    Io(String),
    InvalidJson,
    UnsupportedVersion,
}

impl fmt::Display for AppConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => formatter.write_str("application configuration is missing"),
            Self::Io(message) => {
                write!(formatter, "application configuration I/O failed: {message}")
            }
            Self::InvalidJson => formatter.write_str("application configuration JSON is invalid"),
            Self::UnsupportedVersion => {
                formatter.write_str("application configuration version is unsupported")
            }
        }
    }
}

impl std::error::Error for AppConfigError {}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PersistedConfiguration {
    domain_id: DomainId,
    target_set_id: ArtifactSetId,
    main_stats: SlotMainStats,
    substat_selected: [bool; Substat::COUNT],
    substat_inputs: [String; Substat::COUNT],
    off_set_enabled: bool,
    strongbox_enabled: bool,
    off_set_slot: Slot,
    off_set_main_stat: MainStat,
    off_set_substats: [Substat; 4],
    off_set_value_inputs: [String; 4],
    trial_count_input: String,
    seed_input: String,
    #[serde(default = "default_thread_count_input")]
    thread_count_input: String,
}

impl PersistedConfiguration {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        domain_id: DomainId,
        target_set_id: ArtifactSetId,
        main_stats: SlotMainStats,
        substat_selected: [bool; Substat::COUNT],
        substat_inputs: [String; Substat::COUNT],
        off_set_enabled: bool,
        strongbox_enabled: bool,
        off_set_slot: Slot,
        off_set_main_stat: MainStat,
        off_set_substats: [Substat; 4],
        off_set_value_inputs: [String; 4],
        trial_count_input: String,
        seed_input: String,
        thread_count_input: String,
    ) -> Self {
        Self {
            domain_id,
            target_set_id,
            main_stats,
            substat_selected,
            substat_inputs,
            off_set_enabled,
            strongbox_enabled,
            off_set_slot,
            off_set_main_stat,
            off_set_substats,
            off_set_value_inputs,
            trial_count_input,
            seed_input,
            thread_count_input,
        }
    }

    pub fn domain_id(&self) -> &DomainId {
        &self.domain_id
    }

    pub fn target_set_id(&self) -> &ArtifactSetId {
        &self.target_set_id
    }

    pub const fn main_stats(&self) -> SlotMainStats {
        self.main_stats
    }

    pub const fn substat_selected(&self) -> [bool; Substat::COUNT] {
        self.substat_selected
    }

    pub fn substat_inputs(&self) -> &[String; Substat::COUNT] {
        &self.substat_inputs
    }

    pub const fn off_set_enabled(&self) -> bool {
        self.off_set_enabled
    }

    pub const fn strongbox_enabled(&self) -> bool {
        self.strongbox_enabled
    }

    pub const fn off_set_slot(&self) -> Slot {
        self.off_set_slot
    }

    pub const fn off_set_main_stat(&self) -> MainStat {
        self.off_set_main_stat
    }

    pub const fn off_set_substats(&self) -> [Substat; 4] {
        self.off_set_substats
    }

    pub fn off_set_value_inputs(&self) -> &[String; 4] {
        &self.off_set_value_inputs
    }

    pub fn trial_count_input(&self) -> &str {
        &self.trial_count_input
    }

    pub fn seed_input(&self) -> &str {
        &self.seed_input
    }

    pub fn thread_count_input(&self) -> &str {
        &self.thread_count_input
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppConfigStore {
    path: PathBuf,
}

impl AppConfigStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn for_current_user() -> Result<Self, AppDataDirError> {
        Ok(Self::new(
            application_data_dir("artifact-resin-simulator")?.join(CONFIG_FILE_NAME),
        ))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Result<PersistedConfiguration, AppConfigError> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(AppConfigError::Missing);
            }
            Err(error) => return Err(AppConfigError::Io(error.to_string())),
        };
        let envelope: ConfigurationEnvelope =
            serde_json::from_str(&text).map_err(|_| AppConfigError::InvalidJson)?;
        if envelope.schema_version != CONFIG_SCHEMA_VERSION {
            return Err(AppConfigError::UnsupportedVersion);
        }
        Ok(envelope.configuration)
    }

    pub fn save(&self, configuration: &PersistedConfiguration) -> Result<(), AppConfigError> {
        let envelope = ConfigurationEnvelope {
            schema_version: CONFIG_SCHEMA_VERSION,
            configuration: configuration.clone(),
        };
        let serialized = serde_json::to_vec_pretty(&envelope)
            .map_err(|error| AppConfigError::Io(error.to_string()))?;

        if let Some(parent) = self
            .path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent).map_err(|error| AppConfigError::Io(error.to_string()))?;
        }

        let temporary_path = temporary_configuration_path(&self.path);
        let write_result = (|| {
            let mut file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&temporary_path)
                .map_err(|error| AppConfigError::Io(error.to_string()))?;
            file.write_all(&serialized)
                .map_err(|error| AppConfigError::Io(error.to_string()))?;
            file.sync_all()
                .map_err(|error| AppConfigError::Io(error.to_string()))?;
            replace_configuration_file(&temporary_path, &self.path)
        })();
        if write_result.is_err() {
            let _ = fs::remove_file(&temporary_path);
        }
        write_result
    }
}

fn default_thread_count_input() -> String {
    crate::simulation::default_thread_count().to_string()
}

#[derive(Serialize, Deserialize)]
struct ConfigurationEnvelope {
    schema_version: u32,
    configuration: PersistedConfiguration,
}

fn temporary_configuration_path(path: &Path) -> PathBuf {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(CONFIG_FILE_NAME);
    path.with_file_name(format!(
        ".{file_name}.tmp-{}-{timestamp}",
        std::process::id()
    ))
}

#[cfg(not(windows))]
fn replace_configuration_file(
    temporary_path: &Path,
    destination: &Path,
) -> Result<(), AppConfigError> {
    fs::rename(temporary_path, destination).map_err(|error| AppConfigError::Io(error.to_string()))
}

#[cfg(windows)]
fn replace_configuration_file(
    temporary_path: &Path,
    destination: &Path,
) -> Result<(), AppConfigError> {
    let temporary_path: Vec<u16> = temporary_path
        .as_os_str()
        .encode_wide()
        .chain(once(0))
        .collect();
    let destination: Vec<u16> = destination
        .as_os_str()
        .encode_wide()
        .chain(once(0))
        .collect();
    // MoveFileExW replaces the destination as one filesystem operation when both
    // paths are on the same volume. WRITE_THROUGH also asks Windows to flush the
    // move before returning, preserving the last complete file across a crash.
    let succeeded = unsafe {
        MoveFileExW(
            temporary_path.as_ptr(),
            destination.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    } != 0;
    succeeded
        .then_some(())
        .ok_or_else(|| AppConfigError::Io(std::io::Error::last_os_error().to_string()))
}

#[cfg(windows)]
const MOVEFILE_REPLACE_EXISTING: u32 = 0x0000_0001;
#[cfg(windows)]
const MOVEFILE_WRITE_THROUGH: u32 = 0x0000_0008;

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn MoveFileExW(existing_file_name: *const u16, new_file_name: *const u16, flags: u32) -> i32;
}

pub type ConfigurationStore = AppConfigStore;
