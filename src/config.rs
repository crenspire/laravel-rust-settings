//! The package's configuration section.

use std::fmt;
use std::str::FromStr;

use laravel::config::Section;
use laravel::time::ExactDuration;

/// The column type of the settings table's `settable_id` column, which `SETTINGS_KEY_TYPE` sets.
///
/// Pick the type of the primary keys of the models that own settings. Changing it after the
/// migration has run needs a migration of your own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum KeyType {
    /// A big integer column, for `i64` and `u64` keys. The default.
    #[default]
    Int,
    /// A UUID column, for `Uuid` keys.
    Uuid,
    /// A string column, for ULIDs, other string keys, or a mix of key types.
    String,
}

impl KeyType {
    /// Returns the name `SETTINGS_KEY_TYPE` uses: `int`, `uuid`, or `string`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Int => "int",
            Self::Uuid => "uuid",
            Self::String => "string",
        }
    }
}

impl fmt::Display for KeyType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for KeyType {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "int" => Ok(Self::Int),
            "uuid" => Ok(Self::Uuid),
            "string" => Ok(Self::String),
            other => Err(format!(
                "`{other}` isn't one of int, uuid, or string: set SETTINGS_KEY_TYPE to the type of your models' IDs"
            )),
        }
    }
}

/// The package's settings, read from the environment.
///
/// Applications override fields in `with_config`:
///
/// ```ignore
/// .with_config(|config, _| {
///     config.section_mut::<crenspire_settings::SettingsConfig>().cache_enabled = true;
/// })
/// ```
#[derive(Debug, Clone, Section)]
pub struct SettingsConfig {
    /// Keep each group's stored values in the cache, so loading a group reads the database only
    /// once per `cache_ttl`. Saving a group forgets its cached values. Off unless
    /// `SETTINGS_CACHE_ENABLED` is set.
    #[env("SETTINGS_CACHE_ENABLED", default = false)]
    pub cache_enabled: bool,

    /// The cache store that keeps the values, such as `redis`. The application's default store
    /// (`CACHE_STORE`) unless `SETTINGS_CACHE_STORE` is set.
    #[env("SETTINGS_CACHE_STORE")]
    pub cache_store: Option<String>,

    /// How long cached values live, in seconds. 24 hours unless `SETTINGS_CACHE_TTL` is set.
    #[env("SETTINGS_CACHE_TTL", seconds, default = 86_400)]
    pub cache_ttl: ExactDuration,

    /// The start of every cache key the package writes. `settings` unless
    /// `SETTINGS_CACHE_PREFIX` is set.
    #[env("SETTINGS_CACHE_PREFIX", default = "settings")]
    pub cache_prefix: String,

    /// The column type of `settable_id`. `int` unless `SETTINGS_KEY_TYPE` is set.
    #[env("SETTINGS_KEY_TYPE", default = KeyType::Int)]
    pub key_type: KeyType,

    /// Fill the settings a model doesn't have from the application's global settings, before
    /// falling back to the group's defaults. On unless `SETTINGS_INHERIT_GLOBAL` is set.
    #[env("SETTINGS_INHERIT_GLOBAL", default = true)]
    pub inherit_global: bool,
}

impl SettingsConfig {
    /// Returns the application's settings configuration.
    ///
    /// # Panics
    ///
    /// Panics outside the application's context, or when the application didn't register
    /// [`SettingsServiceProvider`](crate::SettingsServiceProvider).
    #[must_use]
    pub fn current() -> Self {
        laravel::config().section::<Self>().clone()
    }
}
