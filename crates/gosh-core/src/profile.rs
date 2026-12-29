//! The on-disk profile format (`gosh-github-backup-manager.json`),
//! format-compatible with the Godot and iced implementations
//! (same keys/values; JSON key order and number rendering may differ).
//!
//! Semantics replicate `desktop/store.gd` exactly:
//! - Top level: `token` (string|null), `settings`, `backup_history`.
//! - A file that is not a JSON object, or whose `backup_history` is
//!   present but not an array, is corrupt (caller must preserve it and
//!   refuse to save).
//! - Missing settings keys are filled with defaults without
//!   overwriting present values; backup-option defaults are filled per
//!   key when missing or null — both at *resolution* time here, so the
//!   stored JSON keeps its original shape (including unknown keys
//!   anywhere, for downgrade safety).
//! - Godot JSON parses every number as a float, so all numeric reads
//!   accept ints and floats (truncating like GDScript `int()`).

use serde_json::{Map, Value, json};

pub const PROFILE_FILENAME: &str = "gosh-github-backup-manager.json";
pub const PROFILE_DIR_NAME: &str = "gosh-github-backup-manager";
pub const CORRUPT_MESSAGE: &str = "Your saved profile could not be read. It has been preserved.";
pub const HISTORY_LIMIT: usize = 50;

fn as_str(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_string)
}

fn as_bool(value: Option<&Value>) -> Option<bool> {
    value.and_then(Value::as_bool)
}

fn as_i64(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    value
        .as_i64()
        .or_else(|| value.as_u64().map(|n| n.min(i64::MAX as u64) as i64))
        .or_else(|| value.as_f64().map(|n| n as i64))
}

fn as_string_vec(value: Option<&Value>) -> Option<Vec<String>> {
    value?.as_array().map(|items| {
        items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect()
    })
}

fn take_extra(map: &Map<String, Value>, known: &[&str]) -> Map<String, Value> {
    map.iter()
        .filter(|(k, _)| !known.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

// ---------------------------------------------------------------------
// Backup options
// ---------------------------------------------------------------------

pub const DEFAULT_EXCLUDES: [&str; 3] = ["node_modules", ".DS_Store", "Thumbs.db"];

/// Options exactly as stored: every field optional, unknown keys kept.
/// Used for `defaultBackupOptions` (no destination) and for history
/// entry snapshots (with destination).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StoredOptions {
    pub clone_type: Option<String>,
    pub include_forks: Option<bool>,
    pub include_archived: Option<bool>,
    pub split_by: Option<String>,
    pub create_zip: Option<bool>,
    pub zip_compression: Option<i64>,
    pub exclude_patterns: Option<Vec<String>>,
    pub max_concurrent: Option<i64>,
    pub destination: Option<String>,
    pub extra: Map<String, Value>,
}

const OPTION_KEYS: [&str; 9] = [
    "cloneType",
    "includeForks",
    "includeArchived",
    "splitBy",
    "createZip",
    "zipCompression",
    "excludePatterns",
    "maxConcurrent",
    "destination",
];

impl StoredOptions {
    pub fn from_value(value: &Value) -> Self {
        let Some(map) = value.as_object() else {
            return Self::default();
        };
        Self {
            clone_type: as_str(map.get("cloneType")),
            include_forks: as_bool(map.get("includeForks")),
            include_archived: as_bool(map.get("includeArchived")),
            split_by: as_str(map.get("splitBy")),
            create_zip: as_bool(map.get("createZip")),
            zip_compression: as_i64(map.get("zipCompression")),
            exclude_patterns: as_string_vec(map.get("excludePatterns")),
            max_concurrent: as_i64(map.get("maxConcurrent")),
            destination: as_str(map.get("destination")),
            extra: take_extra(map, &OPTION_KEYS),
        }
    }

    pub fn to_value(&self) -> Value {
        let mut map = self.extra.clone();
        let put = |key: &str, value: Value, present: bool, map: &mut Map<String, Value>| {
            if present {
                map.insert(key.to_string(), value);
            }
        };
        // Insert in canonical order after extras removal: build fresh.
        let extra = std::mem::take(&mut map);
        put(
            "cloneType",
            json!(self.clone_type),
            self.clone_type.is_some(),
            &mut map,
        );
        put(
            "includeForks",
            json!(self.include_forks),
            self.include_forks.is_some(),
            &mut map,
        );
        put(
            "includeArchived",
            json!(self.include_archived),
            self.include_archived.is_some(),
            &mut map,
        );
        put(
            "splitBy",
            json!(self.split_by),
            self.split_by.is_some(),
            &mut map,
        );
        put(
            "createZip",
            json!(self.create_zip),
            self.create_zip.is_some(),
            &mut map,
        );
        put(
            "zipCompression",
            json!(self.zip_compression),
            self.zip_compression.is_some(),
            &mut map,
        );
        put(
            "excludePatterns",
            json!(self.exclude_patterns),
            self.exclude_patterns.is_some(),
            &mut map,
        );
        put(
            "maxConcurrent",
            json!(self.max_concurrent),
            self.max_concurrent.is_some(),
            &mut map,
        );
        put(
            "destination",
            json!(self.destination),
            self.destination.is_some(),
            &mut map,
        );
        for (k, v) in extra {
            map.entry(k).or_insert(v);
        }
        Value::Object(map)
    }

    /// Applies the original defaults (store.gd `OPTIONS`) and clamps:
    /// compression 0–9, concurrency 1–8. Note the stored
    /// `destination` field (present in history snapshots) is NOT
    /// used: callers pass the destination explicitly, history
    /// replay included.
    pub fn resolve(&self, destination: &str) -> BackupOptions {
        BackupOptions {
            destination: destination.to_string(),
            clone_type: self
                .clone_type
                .clone()
                .unwrap_or_else(|| "full".to_string()),
            include_forks: self.include_forks.unwrap_or(true),
            include_archived: self.include_archived.unwrap_or(false),
            split_by: self.split_by.clone().unwrap_or_else(|| "owner".to_string()),
            create_zip: self.create_zip.unwrap_or(false),
            zip_compression: self.zip_compression.unwrap_or(6).clamp(0, 9) as u8,
            exclude_patterns: self
                .exclude_patterns
                .clone()
                .unwrap_or_else(|| DEFAULT_EXCLUDES.iter().map(|s| s.to_string()).collect()),
            max_concurrent: self.max_concurrent.unwrap_or(3).clamp(1, 8) as u8,
        }
    }
}

/// Fully-resolved options the backup engine and options UI work with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupOptions {
    pub destination: String,
    pub clone_type: String,
    pub include_forks: bool,
    pub include_archived: bool,
    pub split_by: String,
    pub create_zip: bool,
    pub zip_compression: u8,
    pub exclude_patterns: Vec<String>,
    pub max_concurrent: u8,
}

impl Default for BackupOptions {
    fn default() -> Self {
        StoredOptions::default().resolve("")
    }
}

impl BackupOptions {
    pub fn is_mirror(&self) -> bool {
        self.clone_type == "mirror"
    }

    pub fn split_by_owner(&self) -> bool {
        self.split_by == "owner"
    }

    /// Snapshot stored inside history entries (includes destination).
    pub fn to_stored(&self) -> StoredOptions {
        StoredOptions {
            clone_type: Some(self.clone_type.clone()),
            include_forks: Some(self.include_forks),
            include_archived: Some(self.include_archived),
            split_by: Some(self.split_by.clone()),
            create_zip: Some(self.create_zip),
            zip_compression: Some(i64::from(self.zip_compression)),
            exclude_patterns: Some(self.exclude_patterns.clone()),
            max_concurrent: Some(i64::from(self.max_concurrent)),
            destination: Some(self.destination.clone()),
            extra: Map::new(),
        }
    }
}

// ---------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct AutoBackup {
    pub enabled: bool,
    pub schedule: String,
    pub time: String,
    pub last_run: Option<String>,
    pub extra: Map<String, Value>,
}

impl Default for AutoBackup {
    fn default() -> Self {
        Self {
            enabled: false,
            schedule: "weekly".to_string(),
            time: "03:00".to_string(),
            last_run: None,
            extra: Map::new(),
        }
    }
}

impl AutoBackup {
    fn from_value(value: &Value) -> Self {
        let mut out = Self::default();
        if let Some(map) = value.as_object() {
            out.enabled = as_bool(map.get("enabled")).unwrap_or(false);
            out.schedule = as_str(map.get("schedule")).unwrap_or(out.schedule);
            out.time = as_str(map.get("time")).unwrap_or(out.time);
            out.last_run = as_str(map.get("lastRun"));
            out.extra = take_extra(map, &["enabled", "schedule", "time", "lastRun"]);
        }
        out
    }

    fn to_value(&self) -> Value {
        let mut map = Map::new();
        map.insert("enabled".into(), json!(self.enabled));
        map.insert("schedule".into(), json!(self.schedule));
        map.insert("time".into(), json!(self.time));
        map.insert("lastRun".into(), json!(self.last_run));
        for (k, v) in &self.extra {
            map.entry(k.clone()).or_insert_with(|| v.clone());
        }
        Value::Object(map)
    }
}

impl AutoBackup {
    /// Interval for a schedule string; unknown schedules are weekly.
    pub fn interval_seconds(&self) -> i64 {
        match self.schedule.as_str() {
            "daily" => 86_400,
            "monthly" => 30 * 86_400,
            _ => 7 * 86_400,
        }
    }

    /// Due when enabled, the interval has elapsed since `lastRun`
    /// (or it never ran), and today's configured UTC time has been
    /// reached. Time-of-day uses UTC because the profile stores no
    /// timezone; the settings UI says so.
    pub fn is_due(&self, now_unix: i64) -> bool {
        if !self.enabled {
            return false;
        }
        let last = self
            .last_run
            .as_deref()
            .and_then(crate::format::parse_iso_unix)
            .unwrap_or(0);
        if now_unix.saturating_sub(last) < self.interval_seconds() {
            return false;
        }
        // Hand-edited times outside 00:00-23:59 fall back to the
        // 03:00 default rather than never/always firing.
        let wanted = self
            .time
            .split_once(':')
            .and_then(|(h, m)| Some((h.parse::<i64>().ok()?, m.parse::<i64>().ok()?)))
            .filter(|(h, m)| (0..24).contains(h) && (0..60).contains(m))
            .map(|(h, m)| h * 3600 + m * 60)
            .unwrap_or(3 * 3600);
        now_unix.rem_euclid(86_400) >= wanted
    }
}

/// A user-saved repository filter (Repositories page presets).
/// Stored under `settings.filterPresets`; absent in profiles
/// written by older versions, and preserved by them as an
/// unknown key when present.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterPreset {
    pub name: String,
    pub search: String,
    pub owner: String,
    pub language: String,
    /// "All" | "Public" | "Private" (VisibilityFilter label).
    pub visibility: String,
    /// "Updated" | "Name" | "Stars" | "Size" (SortKey label).
    pub sort: String,
    pub descending: bool,
    /// Unknown keys, preserved for downgrade safety like everywhere
    /// else in the profile format.
    pub extra: Map<String, Value>,
}

impl FilterPreset {
    fn from_value(value: &Value) -> Option<Self> {
        let map = value.as_object()?;
        let name = as_str(map.get("name"))?;
        if name.is_empty() {
            return None;
        }
        Some(Self {
            name,
            search: as_str(map.get("search")).unwrap_or_default(),
            owner: as_str(map.get("owner")).unwrap_or_else(|| "All".to_string()),
            language: as_str(map.get("language")).unwrap_or_else(|| "All".to_string()),
            visibility: as_str(map.get("visibility")).unwrap_or_else(|| "All".to_string()),
            sort: as_str(map.get("sort")).unwrap_or_else(|| "Updated".to_string()),
            descending: as_bool(map.get("descending")).unwrap_or(true),
            extra: take_extra(
                map,
                &[
                    "name",
                    "search",
                    "owner",
                    "language",
                    "visibility",
                    "sort",
                    "descending",
                ],
            ),
        })
    }

    fn to_value(&self) -> Value {
        let mut map = Map::new();
        map.insert("name".into(), json!(self.name));
        map.insert("search".into(), json!(self.search));
        map.insert("owner".into(), json!(self.owner));
        map.insert("language".into(), json!(self.language));
        map.insert("visibility".into(), json!(self.visibility));
        map.insert("sort".into(), json!(self.sort));
        map.insert("descending".into(), json!(self.descending));
        for (k, v) in &self.extra {
            map.entry(k.clone()).or_insert_with(|| v.clone());
        }
        Value::Object(map)
    }
}

/// A named backup combination: options plus the repositories to
/// select (by `full_name`). Stored under `settings.backupPresets`.
#[derive(Debug, Clone, PartialEq)]
pub struct BackupPreset {
    pub name: String,
    pub options: StoredOptions,
    pub repos: Vec<String>,
    /// Unknown keys, preserved for downgrade safety.
    pub extra: Map<String, Value>,
}

impl BackupPreset {
    fn from_value(value: &Value) -> Option<Self> {
        let map = value.as_object()?;
        let name = as_str(map.get("name"))?;
        if name.is_empty() {
            return None;
        }
        Some(Self {
            name,
            options: map
                .get("options")
                .map(StoredOptions::from_value)
                .unwrap_or_default(),
            repos: map
                .get("repos")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            extra: take_extra(map, &["name", "options", "repos"]),
        })
    }

    fn to_value(&self) -> Value {
        let mut map = Map::new();
        map.insert("name".into(), json!(self.name));
        map.insert("options".into(), self.options.to_value());
        map.insert("repos".into(), json!(self.repos));
        for (k, v) in &self.extra {
            map.entry(k.clone()).or_insert_with(|| v.clone());
        }
        Value::Object(map)
    }
}

/// How the window looks. Stored under `settings.appearance`, and only
/// when something differs from the defaults: profiles of people who
/// change nothing stay exactly as older versions wrote them, and older
/// versions keep the object as an unknown key.
///
/// `settings.theme` stays the switch between "system", "light" and
/// "dark" that older versions understand. The names here say *which*
/// light and dark theme that means. They are plain strings, so this
/// crate needs to know nothing about the interface library.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Appearance {
    pub light_theme: Option<String>,
    pub dark_theme: Option<String>,
    /// "compact" | "standard" | "comfortable"
    pub density: Option<String>,
    pub scale: Option<f64>,
    pub high_contrast: bool,
    pub reduce_motion: bool,
    /// Unknown keys, preserved for downgrade safety.
    pub extra: Map<String, Value>,
}

const APPEARANCE_KEYS: [&str; 6] = [
    "lightTheme",
    "darkTheme",
    "density",
    "scale",
    "highContrast",
    "reduceMotion",
];

impl Appearance {
    fn from_value(value: &Value) -> Self {
        let Some(map) = value.as_object() else {
            return Self::default();
        };
        Self {
            light_theme: as_str(map.get("lightTheme")),
            dark_theme: as_str(map.get("darkTheme")),
            density: as_str(map.get("density")),
            scale: map
                .get("scale")
                .and_then(Value::as_f64)
                .filter(|scale| scale.is_finite()),
            high_contrast: as_bool(map.get("highContrast")).unwrap_or(false),
            reduce_motion: as_bool(map.get("reduceMotion")).unwrap_or(false),
            extra: take_extra(map, &APPEARANCE_KEYS),
        }
    }

    fn to_value(&self) -> Value {
        let mut map = Map::new();
        for (key, value) in [
            ("lightTheme", &self.light_theme),
            ("darkTheme", &self.dark_theme),
            ("density", &self.density),
        ] {
            if let Some(value) = value {
                map.insert(key.into(), json!(value));
            }
        }
        if let Some(scale) = self.scale {
            map.insert("scale".into(), json!(scale));
        }
        for (key, on) in [
            ("highContrast", self.high_contrast),
            ("reduceMotion", self.reduce_motion),
        ] {
            if on {
                map.insert(key.into(), json!(true));
            }
        }
        for (k, v) in &self.extra {
            map.entry(k.clone()).or_insert_with(|| v.clone());
        }
        Value::Object(map)
    }
}

/// Column labels the repositories table can show, in order. Older
/// versions do not know "Updated" and leave it out when they save.
pub const REPO_COLUMNS: [&str; 6] = [
    "Visibility",
    "Language",
    "Stars",
    "Size",
    "Updated",
    "Backup",
];

pub fn default_repo_columns() -> Vec<String> {
    REPO_COLUMNS.iter().map(ToString::to_string).collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub theme: String,
    pub default_backup_location: String,
    pub default_backup_options: StoredOptions,
    pub notifications: bool,
    pub auto_backup: AutoBackup,
    pub filter_presets: Vec<FilterPreset>,
    pub backup_presets: Vec<BackupPreset>,
    /// "table" (default) or "grid" — Repositories page layout.
    pub repo_view_mode: String,
    /// Visible repository table columns (subset of REPO_COLUMNS).
    pub repo_columns: Vec<String>,
    pub appearance: Appearance,
    pub extra: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "system".to_string(),
            default_backup_location: String::new(),
            default_backup_options: StoredOptions::default(),
            notifications: true,
            auto_backup: AutoBackup::default(),
            filter_presets: Vec::new(),
            backup_presets: Vec::new(),
            repo_view_mode: "table".to_string(),
            repo_columns: default_repo_columns(),
            appearance: Appearance::default(),
            extra: Map::new(),
        }
    }
}

const SETTINGS_KEYS: [&str; 10] = [
    "theme",
    "defaultBackupLocation",
    "defaultBackupOptions",
    "notifications",
    "autoBackup",
    "filterPresets",
    "backupPresets",
    "repoViewMode",
    "repoColumns",
    "appearance",
];

impl Settings {
    fn from_value(value: &Value) -> Self {
        let mut out = Self::default();
        if let Some(map) = value.as_object() {
            if let Some(theme) = as_str(map.get("theme")) {
                out.theme = theme;
            }
            if let Some(location) = as_str(map.get("defaultBackupLocation")) {
                out.default_backup_location = location;
            }
            if let Some(options) = map.get("defaultBackupOptions") {
                out.default_backup_options = StoredOptions::from_value(options);
            }
            if let Some(notifications) = as_bool(map.get("notifications")) {
                out.notifications = notifications;
            }
            if let Some(auto) = map.get("autoBackup") {
                out.auto_backup = AutoBackup::from_value(auto);
            }
            if let Some(presets) = map.get("filterPresets").and_then(Value::as_array) {
                out.filter_presets = presets
                    .iter()
                    .filter_map(FilterPreset::from_value)
                    .collect();
            }
            if let Some(presets) = map.get("backupPresets").and_then(Value::as_array) {
                out.backup_presets = presets
                    .iter()
                    .filter_map(BackupPreset::from_value)
                    .collect();
            }
            if let Some(mode) = as_str(map.get("repoViewMode")) {
                out.repo_view_mode = mode;
            }
            if let Some(columns) = map.get("repoColumns").and_then(Value::as_array) {
                let parsed: Vec<String> = columns
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .filter(|c| REPO_COLUMNS.contains(&c.as_str()))
                    .collect();
                if !parsed.is_empty() {
                    out.repo_columns = REPO_COLUMNS
                        .iter()
                        .filter(|c| parsed.iter().any(|v| v == *c))
                        .map(ToString::to_string)
                        .collect();
                }
            }
            if let Some(appearance) = map.get("appearance") {
                out.appearance = Appearance::from_value(appearance);
            }
            out.extra = take_extra(map, &SETTINGS_KEYS);
        }
        out
    }

    fn to_value(&self) -> Value {
        let mut map = Map::new();
        map.insert("theme".into(), json!(self.theme));
        map.insert(
            "defaultBackupLocation".into(),
            json!(self.default_backup_location),
        );
        map.insert(
            "defaultBackupOptions".into(),
            self.default_backup_options.to_value(),
        );
        map.insert("notifications".into(), json!(self.notifications));
        map.insert("autoBackup".into(), self.auto_backup.to_value());
        if !self.filter_presets.is_empty() {
            map.insert(
                "filterPresets".into(),
                Value::Array(
                    self.filter_presets
                        .iter()
                        .map(FilterPreset::to_value)
                        .collect(),
                ),
            );
        }
        if !self.backup_presets.is_empty() {
            map.insert(
                "backupPresets".into(),
                Value::Array(
                    self.backup_presets
                        .iter()
                        .map(BackupPreset::to_value)
                        .collect(),
                ),
            );
        }
        if self.repo_view_mode != "table" {
            map.insert("repoViewMode".into(), json!(self.repo_view_mode));
        }
        if self.repo_columns != default_repo_columns() {
            map.insert("repoColumns".into(), json!(self.repo_columns));
        }
        if self.appearance != Appearance::default() {
            map.insert("appearance".into(), self.appearance.to_value());
        }
        for (k, v) in &self.extra {
            map.entry(k.clone()).or_insert_with(|| v.clone());
        }
        Value::Object(map)
    }

    /// Options the Backup page starts with (stored defaults +
    /// default location), as in the original `_ready`.
    pub fn starting_options(&self) -> BackupOptions {
        self.default_backup_options
            .resolve(&self.default_backup_location)
    }

    /// Whether the effective appearance is light. Mirrors the Godot
    /// rule: light when theme is "light", or "system" with a known
    /// light OS appearance. Unknown strings and unknown OS state are
    /// dark.
    pub fn is_light(&self, system_dark: Option<bool>) -> bool {
        self.theme == "light" || (self.theme == "system" && system_dark == Some(false))
    }
}

// ---------------------------------------------------------------------
// History
// ---------------------------------------------------------------------

/// One `backup_history` entry. Backed by its raw JSON object so any
/// field this version does not understand survives a load→save cycle.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryEntry {
    raw: Map<String, Value>,
}

impl HistoryEntry {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: String,
        date: String,
        repo_count: i64,
        total_size: i64,
        duration_millis: i64,
        destination: String,
        status: &str,
        failed_repos: Vec<String>,
        options: &StoredOptions,
    ) -> Self {
        let mut raw = Map::new();
        raw.insert("id".into(), json!(id));
        raw.insert("date".into(), json!(date));
        raw.insert("repoCount".into(), json!(repo_count));
        raw.insert("totalSize".into(), json!(total_size));
        raw.insert("duration".into(), json!(duration_millis));
        raw.insert("destination".into(), json!(destination));
        raw.insert("status".into(), json!(status));
        raw.insert("failedRepos".into(), json!(failed_repos));
        raw.insert("options".into(), options.to_value());
        Self { raw }
    }

    fn from_value(value: &Value) -> Self {
        Self {
            raw: value.as_object().cloned().unwrap_or_default(),
        }
    }

    pub fn to_value(&self) -> Value {
        Value::Object(self.raw.clone())
    }

    pub fn id(&self) -> String {
        as_str(self.raw.get("id")).unwrap_or_default()
    }
    pub fn date(&self) -> String {
        as_str(self.raw.get("date")).unwrap_or_default()
    }
    pub fn repo_count(&self) -> i64 {
        as_i64(self.raw.get("repoCount")).unwrap_or(0)
    }
    pub fn total_size(&self) -> i64 {
        as_i64(self.raw.get("totalSize")).unwrap_or(0)
    }
    pub fn duration_millis(&self) -> i64 {
        as_i64(self.raw.get("duration")).unwrap_or(0)
    }
    pub fn destination(&self) -> String {
        as_str(self.raw.get("destination")).unwrap_or_default()
    }
    pub fn status(&self) -> String {
        as_str(self.raw.get("status")).unwrap_or_default()
    }
    pub fn failed_repos(&self) -> Vec<String> {
        as_string_vec(self.raw.get("failedRepos")).unwrap_or_default()
    }
    pub fn options(&self) -> StoredOptions {
        self.raw
            .get("options")
            .map_or_else(StoredOptions::default, StoredOptions::from_value)
    }
}

/// CSV export of backup history (one row per entry).
pub fn history_csv(entries: &[HistoryEntry]) -> String {
    fn esc(field: &str) -> String {
        // Neutralize spreadsheet formulas: a field a spreadsheet
        // would evaluate (leading =, +, -, @, tab or CR) gets a
        // leading apostrophe so it stays text.
        let formula_like = field
            .chars()
            .next()
            .is_some_and(|c| matches!(c, '=' | '+' | '-' | '@' | '\t' | '\r'));
        let field = if formula_like {
            format!("'{field}")
        } else {
            field.to_string()
        };
        if field.contains([',', '"', '\n', '\r']) {
            format!("\"{}\"", field.replace('"', "\"\""))
        } else {
            field
        }
    }
    let mut out = String::from(
        "id,date,status,repositories,total_size_bytes,duration_ms,destination,failed_repositories\n",
    );
    for entry in entries {
        let failed = entry.failed_repos().join(";");
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{}\n",
            esc(&entry.id()),
            esc(&entry.date()),
            esc(&entry.status()),
            entry.repo_count(),
            entry.total_size(),
            entry.duration_millis(),
            esc(&entry.destination()),
            esc(&failed),
        ));
    }
    out
}

// ---------------------------------------------------------------------
// Profile
// ---------------------------------------------------------------------

/// The profile file could not be understood; it must be preserved and
/// saving must be refused (store.gd `problem`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CorruptProfile;

#[derive(Clone, Default, PartialEq)]
pub struct Profile {
    pub settings: Settings,
    pub backup_history: Vec<HistoryEntry>,
    pub extra: Map<String, Value>,
    token: Option<String>,
    /// A non-string, non-null token value found on disk, kept verbatim
    /// until the token is explicitly set or cleared.
    preserved_token: Option<Value>,
}

/// Manual `Debug` so a stray `{:?}` of the whole profile can never
/// leak the saved token (matching the redacted `Debug` impls for the
/// OAuth types in `gosh-services`).
impl std::fmt::Debug for Profile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Profile")
            .field("settings", &self.settings)
            .field("backup_history", &self.backup_history)
            .field("extra", &self.extra)
            .field("token", &self.token.as_ref().map(|_| "[redacted]"))
            .field(
                "preserved_token",
                &self.preserved_token.as_ref().map(|_| "[redacted]"),
            )
            .finish()
    }
}

const PROFILE_KEYS: [&str; 3] = ["token", "settings", "backup_history"];

impl Profile {
    /// A brand-new profile (no file on disk yet).
    pub fn fresh() -> Self {
        Self::default()
    }

    pub fn parse(text: &str) -> Result<Self, CorruptProfile> {
        let value: Value = serde_json::from_str(text).map_err(|_| CorruptProfile)?;
        let map = value.as_object().ok_or(CorruptProfile)?;
        if let Some(history) = map.get("backup_history")
            && !history.is_array()
        {
            return Err(CorruptProfile);
        }
        let mut profile = Profile {
            settings: map
                .get("settings")
                .map_or_else(Settings::default, Settings::from_value),
            backup_history: map
                .get("backup_history")
                .and_then(Value::as_array)
                .map(|entries| entries.iter().map(HistoryEntry::from_value).collect())
                .unwrap_or_default(),
            extra: take_extra(map, &PROFILE_KEYS),
            ..Default::default()
        };
        match map.get("token") {
            Some(Value::String(token)) => profile.token = Some(token.clone()),
            Some(Value::Null) | None => {}
            Some(other) => profile.preserved_token = Some(other.clone()),
        }
        Ok(profile)
    }

    pub fn to_json(&self) -> String {
        let mut map = Map::new();
        match (&self.token, &self.preserved_token) {
            (Some(token), _) => map.insert("token".into(), json!(token)),
            (None, Some(preserved)) => map.insert("token".into(), preserved.clone()),
            (None, None) => map.insert("token".into(), Value::Null),
        };
        map.insert("settings".into(), self.settings.to_value());
        map.insert(
            "backup_history".into(),
            Value::Array(
                self.backup_history
                    .iter()
                    .map(HistoryEntry::to_value)
                    .collect(),
            ),
        );
        for (k, v) in &self.extra {
            map.entry(k.clone()).or_insert_with(|| v.clone());
        }
        Value::Object(map).to_string()
    }

    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }

    pub fn set_token(&mut self, token: Option<String>) {
        self.token = token;
        self.preserved_token = None;
    }

    /// Prepends an entry and truncates to the newest 50, as the
    /// original does when a backup finishes.
    pub fn push_history(&mut self, entry: HistoryEntry) {
        self.backup_history.insert(0, entry);
        self.backup_history.truncate(HISTORY_LIMIT);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// The legacy profile written by tests/migration.gd before launch.
    const LEGACY: &str = r#"{"token":null,"settings":{"theme":"dark","notifications":false,"defaultBackupLocation":"/tmp/fixture","defaultBackupOptions":{"maxConcurrent":2}},"backup_history":[{"id":"legacy-run","date":"2026-01-01T00:00:00Z","repoCount":1,"totalSize":12,"duration":1000,"destination":"/tmp/fixture","status":"complete","failedRepos":[],"options":{}}]}"#;

    #[test]
    fn legacy_profile_loads_with_defaults_filled() {
        let profile = Profile::parse(LEGACY).unwrap();
        assert_eq!(profile.token(), None);
        assert_eq!(profile.settings.theme, "dark");
        assert!(!profile.settings.notifications);
        assert_eq!(profile.settings.default_backup_location, "/tmp/fixture");
        assert_eq!(profile.settings.auto_backup, AutoBackup::default());
        // "Legacy profile loaded": maxConcurrent==2, destination = default folder.
        let options = profile.settings.starting_options();
        assert_eq!(options.max_concurrent, 2);
        assert_eq!(options.destination, "/tmp/fixture");
        assert_eq!(options.clone_type, "full");
        assert!(options.include_forks);
        assert!(!options.include_archived);
        assert_eq!(options.zip_compression, 6);
        assert_eq!(options.exclude_patterns, DEFAULT_EXCLUDES.to_vec());
        // History entry fully readable, empty options kept empty.
        assert_eq!(profile.backup_history.len(), 1);
        let entry = &profile.backup_history[0];
        assert_eq!(entry.id(), "legacy-run");
        assert_eq!(entry.status(), "complete");
        assert_eq!(entry.repo_count(), 1);
        assert_eq!(entry.options(), StoredOptions::default());
    }

    #[test]
    fn legacy_profile_round_trips() {
        let profile = Profile::parse(LEGACY).unwrap();
        let saved: Value = serde_json::from_str(&profile.to_json()).unwrap();
        let original: Value = serde_json::from_str(LEGACY).unwrap();
        // Everything the user had is still there (saving adds the
        // defaulted autoBackup object, exactly like store.gd saving
        // its merged dictionary).
        assert_eq!(saved["token"], Value::Null);
        assert_eq!(saved["settings"]["theme"], original["settings"]["theme"]);
        assert_eq!(
            saved["settings"]["defaultBackupOptions"],
            original["settings"]["defaultBackupOptions"]
        );
        assert_eq!(saved["backup_history"], original["backup_history"]);
        assert_eq!(saved["settings"]["autoBackup"]["schedule"], json!("weekly"));
    }

    #[test]
    fn corrupt_profiles_are_detected() {
        assert_eq!(Profile::parse(""), Err(CorruptProfile));
        assert_eq!(Profile::parse("{not json"), Err(CorruptProfile));
        assert_eq!(Profile::parse("[]"), Err(CorruptProfile));
        assert_eq!(Profile::parse("42"), Err(CorruptProfile));
        assert_eq!(
            Profile::parse(r#"{"backup_history": {}}"#),
            Err(CorruptProfile)
        );
        // Missing backup_history is fine (Godot defaults it to []).
        assert!(Profile::parse("{}").is_ok());
        assert!(Profile::parse(r#"{"backup_history": []}"#).is_ok());
    }

    #[test]
    fn non_object_settings_and_godot_float_numbers() {
        let profile =
            Profile::parse(r#"{"settings": "oops", "backup_history": [{"repoCount": 3.0}]}"#)
                .unwrap();
        assert_eq!(profile.settings, Settings::default());
        assert_eq!(profile.backup_history[0].repo_count(), 3);

        let profile = Profile::parse(
            r#"{"settings": {"defaultBackupOptions": {"zipCompression": 9.0, "maxConcurrent": 99.0}}}"#,
        )
        .unwrap();
        let options = profile.settings.starting_options();
        assert_eq!(options.zip_compression, 9);
        assert_eq!(options.max_concurrent, 8); // clamped 1..=8
    }

    #[test]
    fn unknown_keys_survive_everywhere() {
        let text = r#"{"token":"abc","futureTop":1,"settings":{"theme":"light","futureSetting":{"x":1},"defaultBackupOptions":{"futureOpt":true},"autoBackup":{"enabled":true,"futureAuto":2}},"backup_history":[{"id":"1","futureField":"keep"}]}"#;
        let profile = Profile::parse(text).unwrap();
        let saved: Value = serde_json::from_str(&profile.to_json()).unwrap();
        assert_eq!(saved["futureTop"], json!(1));
        assert_eq!(saved["settings"]["futureSetting"], json!({"x": 1}));
        assert_eq!(
            saved["settings"]["defaultBackupOptions"]["futureOpt"],
            json!(true)
        );
        assert_eq!(saved["settings"]["autoBackup"]["futureAuto"], json!(2));
        assert_eq!(saved["settings"]["autoBackup"]["enabled"], json!(true));
        assert_eq!(saved["backup_history"][0]["futureField"], json!("keep"));
        assert_eq!(profile.token(), Some("abc"));
    }

    #[test]
    fn fresh_profile_shape() {
        let saved: Value = serde_json::from_str(&Profile::fresh().to_json()).unwrap();
        assert_eq!(saved["token"], Value::Null);
        assert_eq!(saved["settings"]["theme"], json!("system"));
        assert_eq!(saved["settings"]["notifications"], json!(true));
        assert_eq!(saved["backup_history"], json!([]));
        // defaultBackupOptions stays empty in storage (Godot fills a
        // working copy with defaults but a never-saved fresh profile
        // only materializes on first save, in its merged form; ours
        // round-trips to the same effective options either way).
        let round_tripped = Profile::parse(&Profile::fresh().to_json()).unwrap();
        assert_eq!(
            round_tripped.settings.starting_options(),
            BackupOptions::default()
        );
    }

    #[test]
    fn weird_token_preserved_until_set() {
        let mut profile = Profile::parse(r#"{"token": {"odd": true}}"#).unwrap();
        assert_eq!(profile.token(), None);
        let saved: Value = serde_json::from_str(&profile.to_json()).unwrap();
        assert_eq!(saved["token"], json!({"odd": true}));
        profile.set_token(None);
        let saved: Value = serde_json::from_str(&profile.to_json()).unwrap();
        assert_eq!(saved["token"], Value::Null);
    }

    #[test]
    fn debug_never_shows_token() {
        let mut profile = Profile::fresh();
        profile.set_token(Some("ghp_super_secret_value".to_string()));
        let rendered = format!("{profile:?}");
        assert!(!rendered.contains("ghp_super_secret_value"), "{rendered}");
        assert!(rendered.contains("[redacted]"), "{rendered}");
        let preserved = Profile::parse(r#"{"token": {"odd": "preserved-secret"}}"#).unwrap();
        let rendered = format!("{preserved:?}");
        assert!(!rendered.contains("preserved-secret"), "{rendered}");
    }

    #[test]
    fn history_is_newest_first_and_capped() {
        let mut profile = Profile::fresh();
        for i in 0..55 {
            profile.push_history(HistoryEntry::new(
                i.to_string(),
                "2026-01-01T00:00:00Z".into(),
                1,
                0,
                1,
                "/x".into(),
                "complete",
                vec![],
                &StoredOptions::default(),
            ));
        }
        assert_eq!(profile.backup_history.len(), HISTORY_LIMIT);
        assert_eq!(profile.backup_history[0].id(), "54");
        assert_eq!(profile.backup_history[49].id(), "5");
    }

    #[test]
    fn theme_light_rule() {
        let mut settings = Settings::default();
        assert!(!settings.is_light(None));
        assert!(!settings.is_light(Some(true)));
        assert!(settings.is_light(Some(false)));
        settings.theme = "light".into();
        assert!(settings.is_light(Some(true)));
        settings.theme = "dark".into();
        assert!(!settings.is_light(Some(false)));
        settings.theme = "neon".into();
        assert!(!settings.is_light(Some(false)));
    }

    #[test]
    fn options_snapshot_includes_destination() {
        let options = BackupOptions {
            destination: "/data/backups".into(),
            ..BackupOptions::default()
        };
        let stored = options.to_stored();
        let value = stored.to_value();
        assert_eq!(value["destination"], json!("/data/backups"));
        assert_eq!(value["cloneType"], json!("full"));
        assert_eq!(
            StoredOptions::from_value(&value).resolve("/data/backups"),
            options
        );
    }

    #[test]
    fn filter_presets_round_trip_and_default_absent() {
        // Legacy profile without the key: defaults to empty, and a
        // re-save does not invent the key.
        let legacy = Profile::parse(r#"{"settings":{"theme":"dark"}}"#).unwrap();
        assert!(legacy.settings.filter_presets.is_empty());
        assert!(!legacy.to_json().contains("filterPresets"));

        let mut profile = Profile::fresh();
        profile.settings.filter_presets.push(FilterPreset {
            name: "My Rust".to_string(),
            search: "lang:Rust pushed:<30d".to_string(),
            owner: "All".to_string(),
            language: "All".to_string(),
            visibility: "Private".to_string(),
            sort: "Stars".to_string(),
            descending: false,
            extra: Map::new(),
        });
        let json = profile.to_json();
        let back = Profile::parse(&json).unwrap();
        assert_eq!(
            back.settings.filter_presets,
            profile.settings.filter_presets
        );
    }

    #[test]
    fn feature_settings_round_trip_and_stay_absent_by_default() {
        let mut profile = Profile::fresh();
        assert!(!profile.to_json().contains("backupPresets"));
        assert!(!profile.to_json().contains("repoViewMode"));
        assert!(!profile.to_json().contains("repoColumns"));

        profile.settings.repo_view_mode = "grid".to_string();
        profile.settings.repo_columns = vec!["Language".to_string(), "Backup".to_string()];
        profile.settings.backup_presets.push(BackupPreset {
            name: "Weekly mirror".to_string(),
            options: StoredOptions::default(),
            repos: vec!["o/a".to_string(), "o/b".to_string()],
            extra: Map::new(),
        });
        let back = Profile::parse(&profile.to_json()).unwrap();
        assert_eq!(back.settings.repo_view_mode, "grid");
        assert_eq!(
            back.settings.repo_columns,
            vec!["Language".to_string(), "Backup".to_string()]
        );
        assert_eq!(back.settings.backup_presets.len(), 1);
        assert_eq!(back.settings.backup_presets[0].repos.len(), 2);
    }

    #[test]
    fn appearance_round_trips_and_stays_absent_by_default() {
        let mut profile = Profile::parse(LEGACY).unwrap();
        assert_eq!(profile.settings.appearance, Appearance::default());
        assert!(!profile.to_json().contains("appearance"));
        profile.settings.appearance = Appearance {
            light_theme: Some("white".into()),
            dark_theme: Some("g90".into()),
            density: Some("compact".into()),
            scale: Some(1.25),
            high_contrast: true,
            reduce_motion: false,
            extra: Map::new(),
        };
        let json = profile.to_json();
        assert!(!json.contains("reduceMotion"));
        let back = Profile::parse(&json).unwrap();
        assert_eq!(back.settings.appearance, profile.settings.appearance);
        // The switch that older versions read is untouched.
        assert_eq!(back.settings.theme, "dark");
    }

    #[test]
    fn appearance_keeps_unknown_keys_and_ignores_wrong_types() {
        let text = r#"{"settings":{"appearance":{"scale":"big","density":3,"highContrast":"yes","accent":"teal"}}}"#;
        let profile = Profile::parse(text).unwrap();
        let appearance = &profile.settings.appearance;
        assert_eq!(appearance.scale, None);
        assert_eq!(appearance.density, None);
        assert!(!appearance.high_contrast);
        assert!(profile.to_json().contains(r#""accent":"teal""#));
        let broken = Profile::parse(r#"{"settings":{"appearance":7}}"#).unwrap();
        assert_eq!(broken.settings.appearance, Appearance::default());
    }

    #[test]
    fn preset_unknown_keys_survive_round_trip() {
        let text = r#"{"settings":{"filterPresets":[{"name":"x","futureKey":7}],"backupPresets":[{"name":"y","futureKey":true}]}}"#;
        let profile = Profile::parse(text).unwrap();
        let saved: Value = serde_json::from_str(&profile.to_json()).unwrap();
        assert_eq!(saved["settings"]["filterPresets"][0]["futureKey"], json!(7));
        assert_eq!(
            saved["settings"]["backupPresets"][0]["futureKey"],
            json!(true)
        );
    }

    #[test]
    fn auto_backup_due_logic() {
        let mut auto = AutoBackup::default();
        let morning = crate::format::parse_iso_unix("2026-01-08T04:00:00Z").unwrap();
        assert!(!auto.is_due(morning), "disabled by default");
        auto.enabled = true;
        assert!(auto.is_due(morning), "never ran + past 03:00 UTC");
        let early = crate::format::parse_iso_unix("2026-01-08T01:00:00Z").unwrap();
        assert!(!auto.is_due(early), "before configured time");
        auto.last_run = Some("2026-01-08T03:30:00Z".to_string());
        assert!(!auto.is_due(morning), "ran within the week");
        let next_week = crate::format::parse_iso_unix("2026-01-15T04:00:00Z").unwrap();
        assert!(auto.is_due(next_week), "a week later, past the time");
    }

    #[test]
    fn auto_backup_extreme_values_do_not_overflow() {
        let mut auto = AutoBackup {
            enabled: true,
            ..AutoBackup::default()
        };
        // A hand-edited far-past lastRun must not overflow now-last.
        auto.last_run = Some("-4713-01-01T00:00:00Z".to_string());
        let now = crate::format::parse_iso_unix("2026-01-08T04:00:00Z").unwrap();
        assert!(auto.is_due(now));
        // An invalid stored time falls back to the 03:00 default
        // instead of never/always firing.
        auto.last_run = None;
        auto.time = "25:99".to_string();
        assert!(auto.is_due(now), "04:00 is past the 03:00 fallback");
        let early = crate::format::parse_iso_unix("2026-01-08T01:00:00Z").unwrap();
        assert!(!auto.is_due(early), "01:00 is before the 03:00 fallback");
    }

    #[test]
    fn history_csv_escapes_fields() {
        let entry = HistoryEntry::new(
            "run,1".to_string(),
            "2026-01-01T00:00:00Z".to_string(),
            2,
            100,
            1500,
            "/tmp/some,where".to_string(),
            "complete",
            vec!["o/a".to_string()],
            &StoredOptions::default(),
        );
        let csv = history_csv(&[entry]);
        assert!(csv.starts_with("id,date,status,"));
        assert!(csv.contains("\"run,1\""));
        assert!(csv.contains("\"/tmp/some,where\""));
        assert!(csv.contains(",o/a\n") || csv.trim_end().ends_with("o/a"));

        // CR-bearing fields are quoted, and formula-leading fields
        // are defanged so a spreadsheet cannot evaluate them.
        let entry = HistoryEntry::new(
            "=cmd".to_string(),
            "2026-01-01T00:00:00Z".to_string(),
            1,
            0,
            1,
            "/tmp/a\rb".to_string(),
            "complete",
            vec![],
            &StoredOptions::default(),
        );
        let csv = history_csv(&[entry]);
        assert!(csv.contains("'=cmd"), "{csv}");
        assert!(csv.contains("\"/tmp/a\rb\""), "{csv}");
    }

    #[test]
    fn unicode_and_long_paths_round_trip() {
        let long_segment = "d".repeat(200);
        let location = format!("/tmp/bäckups-日本語/{long_segment}/répos");
        let mut profile = Profile::parse(LEGACY).unwrap();
        profile
            .settings
            .default_backup_location
            .clone_from(&location);
        profile.set_token(Some("tökèn-🔑".to_string()));
        let reparsed = Profile::parse(&profile.to_json()).unwrap();
        assert_eq!(reparsed.settings.default_backup_location, location);
        assert_eq!(reparsed.token(), Some("tökèn-🔑"));
    }

    #[test]
    fn truncated_and_bom_prefixed_profiles_are_corrupt_not_panics() {
        assert!(Profile::parse("{\"token\":").is_err());
        assert!(Profile::parse("").is_err());
        assert!(Profile::parse("\u{feff}{}").is_err());
    }
}
