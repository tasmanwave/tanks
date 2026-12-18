//! Atomic, versioned persistence for settings and high scores.
//!
//! The caller supplies the configuration directory; this module never guesses
//! a platform path. Files are written to a temporary file in the same directory
//! and then renamed into place, and load failures never panic: the game falls
//! back to defaults with a warning and preserves a corrupt file as `.bak`.

use std::ffi::OsStr;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;

use crate::highscores::{HIGH_SCORES_VERSION, HighScores};
use crate::settings::{SETTINGS_VERSION, Settings};

/// File name of the persisted settings inside the configuration directory.
pub const SETTINGS_FILE_NAME: &str = "settings.ron";

/// File name of the persisted high scores inside the configuration directory.
pub const HIGH_SCORES_FILE_NAME: &str = "highscores.ron";

/// Suffix appended to a file that failed to load.
pub const BACKUP_SUFFIX: &str = ".bak";

/// Result category of a load operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadStatus {
    /// The file was read and validated.
    Loaded,
    /// No file exists yet; the caller is on a first run.
    Missing,
    /// The file could not be read or parsed as RON.
    Corrupt,
    /// The file parsed but declares an unsupported schema version.
    UnsupportedVersion,
    /// The file parsed but contains invalid values.
    Invalid,
}

/// Outcome of loading settings.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsLoad {
    /// Loaded settings, or defaults after a failure.
    pub settings: Settings,
    /// The category of the outcome.
    pub status: LoadStatus,
    /// Human-readable warning when defaults were restored or a file was moved.
    pub warning: Option<String>,
    /// Whether stored values were discarded in favor of defaults.
    pub restored_defaults: bool,
}

impl SettingsLoad {
    /// Whether this load found no settings file (a first run).
    pub fn is_first_run(&self) -> bool {
        self.status == LoadStatus::Missing
    }
}

/// Outcome of loading high scores.
#[derive(Debug, Clone, PartialEq)]
pub struct HighScoreLoad {
    /// Loaded high scores, or an empty table after a failure.
    pub high_scores: HighScores,
    /// The category of the outcome.
    pub status: LoadStatus,
    /// Human-readable warning when the table was reset or a file was moved.
    pub warning: Option<String>,
    /// Whether stored values were discarded in favor of an empty table.
    pub restored_defaults: bool,
}

impl HighScoreLoad {
    /// Whether this load found no high-score file (a first run).
    pub fn is_first_run(&self) -> bool {
        self.status == LoadStatus::Missing
    }
}

/// Return the settings file path inside `dir`.
pub fn settings_path(dir: &Path) -> PathBuf {
    dir.join(SETTINGS_FILE_NAME)
}

/// Return the high-score file path inside `dir`.
pub fn high_scores_path(dir: &Path) -> PathBuf {
    dir.join(HIGH_SCORES_FILE_NAME)
}

/// Load settings from `dir/settings.ron`.
///
/// A missing file yields defaults with [`LoadStatus::Missing`] and no warning.
/// Unreadable, malformed, wrong-version, or invalid files yield defaults with
/// a warning and [`SettingsLoad::restored_defaults`] set; the bad file is moved
/// aside to `settings.ron.bak` when possible.
pub fn load_settings(dir: &Path) -> SettingsLoad {
    let path = settings_path(dir);
    let contents = match read_config_file(&path) {
        Ok(contents) => contents,
        Err(ReadError::Missing) => {
            return SettingsLoad {
                settings: Settings::default(),
                status: LoadStatus::Missing,
                warning: None,
                restored_defaults: false,
            };
        }
        Err(ReadError::Unreadable {
            message,
            can_backup: false,
        }) => {
            return SettingsLoad {
                settings: Settings::default(),
                status: LoadStatus::Corrupt,
                warning: Some(format!(
                    "The settings path {} {message}; using default settings.",
                    path.display()
                )),
                restored_defaults: true,
            };
        }
        Err(ReadError::Unreadable {
            message,
            can_backup: true,
        }) => {
            return settings_fallback(&path, LoadStatus::Corrupt, message);
        }
    };

    let settings: Settings = match ron::from_str(&contents) {
        Ok(settings) => settings,
        Err(error) => {
            return settings_fallback(
                &path,
                LoadStatus::Corrupt,
                format!("could not be parsed as RON: {error}"),
            );
        }
    };

    if settings.version != SETTINGS_VERSION {
        return settings_fallback(
            &path,
            LoadStatus::UnsupportedVersion,
            format!(
                "uses unsupported version {} (expected {SETTINGS_VERSION})",
                settings.version
            ),
        );
    }

    if let Err(error) = settings.validate() {
        return settings_fallback(
            &path,
            LoadStatus::Invalid,
            format!("failed validation: {error}"),
        );
    }

    SettingsLoad {
        settings,
        status: LoadStatus::Loaded,
        warning: None,
        restored_defaults: false,
    }
}

/// Save settings to `dir/settings.ron` atomically.
///
/// Returns [`io::ErrorKind::InvalidInput`] if `settings` does not validate.
pub fn save_settings(dir: &Path, settings: &Settings) -> io::Result<()> {
    settings
        .validate()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error.to_string()))?;
    let contents = serialize_pretty(settings)?;
    write_atomic(&settings_path(dir), &contents)
}

/// Load high scores from `dir/highscores.ron`.
///
/// A missing file yields an empty table with [`LoadStatus::Missing`] and no
/// warning. Unreadable, malformed, wrong-version, or invalid files yield an
/// empty table with a warning and [`HighScoreLoad::restored_defaults`] set; the
/// bad file is moved aside to `highscores.ron.bak` when possible.
pub fn load_high_scores(dir: &Path) -> HighScoreLoad {
    let path = high_scores_path(dir);
    let contents = match read_config_file(&path) {
        Ok(contents) => contents,
        Err(ReadError::Missing) => {
            return HighScoreLoad {
                high_scores: HighScores::default(),
                status: LoadStatus::Missing,
                warning: None,
                restored_defaults: false,
            };
        }
        Err(ReadError::Unreadable {
            message,
            can_backup: false,
        }) => {
            return HighScoreLoad {
                high_scores: HighScores::default(),
                status: LoadStatus::Corrupt,
                warning: Some(format!(
                    "The high-score path {} {message}; starting with an empty table.",
                    path.display()
                )),
                restored_defaults: true,
            };
        }
        Err(ReadError::Unreadable {
            message,
            can_backup: true,
        }) => {
            return high_scores_fallback(&path, LoadStatus::Corrupt, message);
        }
    };

    let high_scores: HighScores = match ron::from_str(&contents) {
        Ok(high_scores) => high_scores,
        Err(error) => {
            return high_scores_fallback(
                &path,
                LoadStatus::Corrupt,
                format!("could not be parsed as RON: {error}"),
            );
        }
    };

    if high_scores.version != HIGH_SCORES_VERSION {
        return high_scores_fallback(
            &path,
            LoadStatus::UnsupportedVersion,
            format!(
                "uses unsupported version {} (expected {HIGH_SCORES_VERSION})",
                high_scores.version
            ),
        );
    }

    if let Err(error) = high_scores.validate() {
        return high_scores_fallback(
            &path,
            LoadStatus::Invalid,
            format!("failed validation: {error}"),
        );
    }

    HighScoreLoad {
        high_scores,
        status: LoadStatus::Loaded,
        warning: None,
        restored_defaults: false,
    }
}

/// Save high scores to `dir/highscores.ron` atomically.
///
/// Returns [`io::ErrorKind::InvalidInput`] if `high_scores` does not validate.
pub fn save_high_scores(dir: &Path, high_scores: &HighScores) -> io::Result<()> {
    high_scores
        .validate()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error.to_string()))?;
    let contents = serialize_pretty(high_scores)?;
    write_atomic(&high_scores_path(dir), &contents)
}

fn settings_fallback(path: &Path, status: LoadStatus, reason: impl fmt::Display) -> SettingsLoad {
    let warning = fallback_warning(path, &reason.to_string(), backup_file(path));
    SettingsLoad {
        settings: Settings::default(),
        status,
        warning: Some(warning),
        restored_defaults: true,
    }
}

fn high_scores_fallback(
    path: &Path,
    status: LoadStatus,
    reason: impl fmt::Display,
) -> HighScoreLoad {
    let warning = fallback_warning(path, &reason.to_string(), backup_file(path));
    HighScoreLoad {
        high_scores: HighScores::default(),
        status,
        warning: Some(warning),
        restored_defaults: true,
    }
}

fn fallback_warning(path: &Path, reason: &str, backup: Result<PathBuf, io::Error>) -> String {
    let reason = if reason.chars().count() > 100 {
        let shortened: String = reason.chars().take(99).collect();
        format!("{shortened}…")
    } else {
        reason.to_string()
    };
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    match backup {
        Ok(backup) => format!(
            "{name} {reason}; defaults restored. Backup: {}.",
            backup
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| backup.display().to_string())
        ),
        Err(_) => format!("{name} {reason}; defaults restored."),
    }
}

enum ReadError {
    Missing,
    Unreadable { message: String, can_backup: bool },
}

fn read_config_file(path: &Path) -> Result<String, ReadError> {
    match fs::metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(ReadError::Missing),
        Err(error) => Err(ReadError::Unreadable {
            message: format!("could not be inspected: {error}"),
            can_backup: false,
        }),
        Ok(metadata) if !metadata.is_file() => Err(ReadError::Unreadable {
            message: "is not a regular file".to_owned(),
            can_backup: false,
        }),
        Ok(_) => fs::read_to_string(path).map_err(|error| ReadError::Unreadable {
            message: format!("could not be read: {error}"),
            can_backup: true,
        }),
    }
}

/// Move a bad config file aside, replacing any previous backup.
fn backup_file(path: &Path) -> io::Result<PathBuf> {
    let backup = backup_path(path);
    if backup.exists() {
        fs::remove_file(&backup)?;
    }
    match fs::rename(path, &backup) {
        Ok(()) => Ok(backup),
        Err(rename_error) => match fs::copy(path, &backup) {
            Ok(_) => {
                // The copy is safe even if removing the original fails; the
                // next load will try again and still find the backup.
                let _ = fs::remove_file(path);
                Ok(backup)
            }
            Err(copy_error) => Err(io::Error::other(format!(
                "could not move the file to {}: {rename_error}; copying it also failed: {copy_error}",
                backup.display()
            ))),
        },
    }
}

fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(BACKUP_SUFFIX);
    PathBuf::from(name)
}

fn serialize_pretty<T: Serialize>(value: &T) -> io::Result<String> {
    let mut contents = ron::ser::to_string_pretty(value, ron::ser::PrettyConfig::default())
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?;
    if !contents.ends_with('\n') {
        contents.push('\n');
    }
    Ok(contents)
}

static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Write `contents` to a temporary file in the destination directory, sync it,
/// and rename it over `path`.
fn write_atomic(path: &Path, contents: &str) -> io::Result<()> {
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    fs::create_dir_all(parent)?;

    let file_name = path.file_name().and_then(OsStr::to_str).unwrap_or("config");

    let (temporary_path, mut file) = loop {
        let sequence = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{file_name}.{}.{}.tmp", process::id(), sequence));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => break (candidate, file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    };

    let write_result = file
        .write_all(contents.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);

    let result = write_result.and_then(|()| replace_file(&temporary_path, path));
    if result.is_err() {
        let _ = fs::remove_file(&temporary_path);
    }
    result
}

fn replace_file(temporary: &Path, destination: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        // `std::fs::rename` does not replace an existing destination on
        // Windows. Retry after removing it, which is the closest atomic-ish
        // behaviour the standard library offers there.
        match fs::rename(temporary, destination) {
            Ok(()) => Ok(()),
            Err(first_error) => {
                if destination.exists() {
                    fs::remove_file(destination)?;
                    fs::rename(temporary, destination)
                } else {
                    Err(first_error)
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        fs::rename(temporary, destination)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::*;
    use crate::highscores::{HighScoreEntry, MAX_HIGH_SCORES};

    fn write_raw(path: &Path, contents: &str) {
        fs::write(path, contents).expect("write fixture");
    }

    fn serialize<T: Serialize>(value: &T) -> String {
        serialize_pretty(value).expect("serialize fixture")
    }

    fn read_dir_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .expect("read dir")
            .map(|entry| {
                entry
                    .expect("dir entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    fn sample_settings() -> Settings {
        Settings {
            player_name: "Ada".into(),
            master_volume: 55,
            effects_volume: 35,
            window_mode: crate::settings::WindowMode::BorderlessFullscreen,
            ui_scale: 1.25,
            ..Settings::default()
        }
    }

    fn sample_scores() -> HighScores {
        let mut scores = HighScores::new();
        assert!(scores.record(
            HighScoreEntry::new(4200, 3, "2026-12-06", vec!["Ada".into()]).expect("valid entry")
        ));
        assert!(
            scores.record(
                HighScoreEntry::new(9001, 5, "2026-12-07", vec!["Ada".into(), "Bob".into()])
                    .expect("valid entry")
            )
        );
        scores
    }

    #[test]
    fn settings_round_trip() {
        let dir = tempdir().expect("temp dir");
        let settings = sample_settings();

        save_settings(dir.path(), &settings).expect("save settings");
        let loaded = load_settings(dir.path());

        assert_eq!(loaded.status, LoadStatus::Loaded);
        assert_eq!(loaded.settings, settings);
        assert!(loaded.warning.is_none());
        assert!(!loaded.restored_defaults);
        assert!(!loaded.is_first_run());
        assert_eq!(
            read_dir_names(dir.path()),
            vec![SETTINGS_FILE_NAME.to_owned()],
            "no temporary files remain after an atomic save"
        );
    }

    #[test]
    fn overwriting_settings_keeps_the_latest_values() {
        let dir = tempdir().expect("temp dir");
        let mut settings = sample_settings();
        save_settings(dir.path(), &settings).expect("first save");

        settings.player_name = "Grace".into();
        save_settings(dir.path(), &settings).expect("second save");
        assert_eq!(load_settings(dir.path()).settings, settings);
    }

    #[test]
    fn missing_settings_are_a_clean_first_run() {
        let dir = tempdir().expect("temp dir");
        let loaded = load_settings(dir.path());

        assert_eq!(loaded.status, LoadStatus::Missing);
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.warning.is_none());
        assert!(!loaded.restored_defaults);
        assert!(loaded.is_first_run());
        assert!(fs::read_dir(dir.path()).expect("read dir").next().is_none());
    }

    #[test]
    fn corrupt_settings_fall_back_and_leave_a_backup() {
        let dir = tempdir().expect("temp dir");
        let path = settings_path(dir.path());
        let corrupt = "Settings(version: 1, player_name: \"Ada\"";
        write_raw(&path, corrupt);

        let loaded = load_settings(dir.path());

        assert_eq!(loaded.status, LoadStatus::Corrupt);
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.restored_defaults);
        let warning = loaded.warning.expect("warning is reported");
        assert!(warning.contains("could not be parsed"), "{warning}");
        assert!(warning.contains("settings.ron.bak"), "{warning}");

        let backup = backup_path(&path);
        assert_eq!(fs::read_to_string(&backup).expect("read backup"), corrupt);
        assert!(!path.exists(), "the corrupt file is moved aside");
    }

    #[test]
    fn invalid_settings_values_fall_back() {
        let dir = tempdir().expect("temp dir");
        let path = settings_path(dir.path());
        let invalid = Settings {
            master_volume: 101,
            ..Default::default()
        };
        write_raw(&path, &serialize(&invalid));

        let loaded = load_settings(dir.path());

        assert_eq!(loaded.status, LoadStatus::Invalid);
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.restored_defaults);
        let warning = loaded.warning.expect("warning is reported");
        assert!(warning.contains("failed validation"), "{warning}");
        assert!(backup_path(&path).exists());
    }

    #[test]
    fn unsupported_settings_version_falls_back() {
        let dir = tempdir().expect("temp dir");
        let path = settings_path(dir.path());
        let future = Settings {
            version: SETTINGS_VERSION + 1,
            ..Default::default()
        };
        write_raw(&path, &serialize(&future));

        let loaded = load_settings(dir.path());

        assert_eq!(loaded.status, LoadStatus::UnsupportedVersion);
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.restored_defaults);
        assert!(loaded.warning.expect("warning").contains("version"));
        assert!(backup_path(&path).exists());
    }

    #[test]
    fn saving_invalid_settings_is_rejected() {
        let dir = tempdir().expect("temp dir");
        let invalid = Settings {
            ui_scale: 10.0,
            ..Default::default()
        };

        let error = save_settings(dir.path(), &invalid).expect_err("invalid settings");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(!settings_path(dir.path()).exists());
    }

    #[test]
    fn high_scores_round_trip() {
        let dir = tempdir().expect("temp dir");
        let scores = sample_scores();

        save_high_scores(dir.path(), &scores).expect("save scores");
        let loaded = load_high_scores(dir.path());

        assert_eq!(loaded.status, LoadStatus::Loaded);
        assert_eq!(loaded.high_scores, scores);
        assert!(loaded.warning.is_none());
        assert!(!loaded.restored_defaults);
        assert!(!loaded.is_first_run());
        assert_eq!(
            read_dir_names(dir.path()),
            vec![HIGH_SCORES_FILE_NAME.to_owned()]
        );
    }

    #[test]
    fn missing_high_scores_are_a_clean_first_run() {
        let dir = tempdir().expect("temp dir");
        let loaded = load_high_scores(dir.path());

        assert_eq!(loaded.status, LoadStatus::Missing);
        assert_eq!(loaded.high_scores, HighScores::default());
        assert!(loaded.warning.is_none());
        assert!(!loaded.restored_defaults);
        assert!(loaded.is_first_run());
    }

    #[test]
    fn corrupt_high_scores_fall_back_and_leave_a_backup() {
        let dir = tempdir().expect("temp dir");
        let path = high_scores_path(dir.path());
        let corrupt = "HighScores(version: 1, entries: [";
        write_raw(&path, corrupt);

        let loaded = load_high_scores(dir.path());

        assert_eq!(loaded.status, LoadStatus::Corrupt);
        assert_eq!(loaded.high_scores, HighScores::default());
        assert!(loaded.restored_defaults);
        let warning = loaded.warning.expect("warning is reported");
        assert!(warning.contains("highscores.ron.bak"), "{warning}");
        assert_eq!(
            fs::read_to_string(backup_path(&path)).expect("read backup"),
            corrupt
        );
        assert!(!path.exists());
    }

    #[test]
    fn invalid_high_score_ranges_fall_back() {
        let dir = tempdir().expect("temp dir");
        let path = high_scores_path(dir.path());
        let mut invalid = HighScores::new();
        invalid.entries.push(HighScoreEntry {
            score: 10,
            stage_reached: 9,
            date: "2026-12-06".into(),
            participants: vec!["Ada".into()],
        });
        write_raw(&path, &serialize(&invalid));

        let loaded = load_high_scores(dir.path());

        assert_eq!(loaded.status, LoadStatus::Invalid);
        assert_eq!(loaded.high_scores, HighScores::default());
        assert!(loaded.restored_defaults);
        assert!(loaded.warning.expect("warning").contains("stage reached"));
        assert!(backup_path(&path).exists());
    }

    #[test]
    fn oversized_high_score_tables_fall_back() {
        let dir = tempdir().expect("temp dir");
        let path = high_scores_path(dir.path());
        let mut invalid = HighScores::new();
        for index in 0..=MAX_HIGH_SCORES {
            invalid.entries.push(HighScoreEntry {
                score: 100 - index as u64,
                stage_reached: 1,
                date: "2026-12-06".into(),
                participants: vec!["Ada".into()],
            });
        }
        write_raw(&path, &serialize(&invalid));

        let loaded = load_high_scores(dir.path());

        assert_eq!(loaded.status, LoadStatus::Invalid);
        assert_eq!(loaded.high_scores, HighScores::default());
        assert!(backup_path(&path).exists());
    }

    #[test]
    fn unsupported_high_score_version_falls_back() {
        let dir = tempdir().expect("temp dir");
        let path = high_scores_path(dir.path());
        let mut future = HighScores::new();
        future.version = HIGH_SCORES_VERSION + 1;
        write_raw(&path, &serialize(&future));

        let loaded = load_high_scores(dir.path());

        assert_eq!(loaded.status, LoadStatus::UnsupportedVersion);
        assert_eq!(loaded.high_scores, HighScores::default());
        assert!(loaded.restored_defaults);
        assert!(backup_path(&path).exists());
    }

    #[test]
    fn saving_invalid_high_scores_is_rejected() {
        let dir = tempdir().expect("temp dir");
        let mut invalid = HighScores::new();
        invalid.entries.push(HighScoreEntry {
            score: 1,
            stage_reached: 0,
            date: String::new(),
            participants: Vec::new(),
        });

        let error = save_high_scores(dir.path(), &invalid).expect_err("invalid scores");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(!high_scores_path(dir.path()).exists());
    }

    #[test]
    fn a_directory_in_place_of_the_file_is_reported_without_being_moved() {
        let dir = tempdir().expect("temp dir");
        let path = settings_path(dir.path());
        fs::create_dir(&path).expect("create directory at file path");

        let loaded = load_settings(dir.path());

        assert_eq!(loaded.status, LoadStatus::Corrupt);
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.restored_defaults);
        assert!(path.is_dir(), "directories are not renamed to .bak");
    }
}
