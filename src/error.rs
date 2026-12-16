//! The package's errors.

use laravel::errors::Status;

use crate::config::KeyType;

/// An error from loading, saving, or migrating settings.
///
/// Returned inside [`laravel::Error`]; find it with `error.downcast_ref::<SettingsError>()`.
#[derive(Debug, thiserror::Error, Status)]
#[non_exhaustive]
pub enum SettingsError {
    /// [`SettingsGroup::set`](crate::SettingsGroup::set) was given a locked setting.
    #[error("settings: {group}.{name} is locked for {scope}, so it can't be changed: unlock it first")]
    #[status(423)]
    Locked {
        /// The setting's group.
        group: String,
        /// The setting's name.
        name: String,
        /// Who the setting belongs to, such as `global` or `user:42`.
        scope: String,
    },

    /// A setting name that the group's struct doesn't have.
    #[error("settings: the group {group} has no setting named `{name}`")]
    #[status(404)]
    UnknownSetting {
        /// The group's name.
        group: String,
        /// The unknown name.
        name: String,
    },

    /// A value that doesn't fit the setting's type, or a stored value that doesn't.
    #[error("settings: {group}.{name} can't hold that value: {reason}")]
    #[status(422)]
    InvalidValue {
        /// The setting's group.
        group: String,
        /// The setting's name.
        name: String,
        /// Why the value doesn't fit.
        reason: String,
    },

    /// A group whose struct doesn't serialize to a JSON object of settings.
    #[error(
        "settings: the group {group} doesn't serialize to a JSON object, so its fields can't be settings: {reason}"
    )]
    InvalidGroup {
        /// The group's name.
        group: String,
        /// What went wrong.
        reason: String,
    },

    /// A scope whose key doesn't parse as the `settable_id` column's type.
    #[error(
        "settings: the model key `{key}` isn't a {key_type} key: set SETTINGS_KEY_TYPE to the type of your models' IDs"
    )]
    InvalidKey {
        /// The model's key.
        key: String,
        /// The configured key type.
        key_type: KeyType,
    },

    /// A migration key that doesn't name a group and a setting, such as `general.site_name`.
    #[error(
        "settings: the key `{0}` doesn't name a group and a setting: write it as group.name, such as general.site_name"
    )]
    InvalidMigrationKey(String),

    /// [`SettingsMigrator::add`](crate::SettingsMigrator::add) was given a setting that exists.
    #[error("settings: the setting {0} already exists: use update to change its value")]
    #[status(409)]
    SettingExists(String),

    /// A [`SettingsMigrator`](crate::SettingsMigrator) method was given a setting with no row.
    #[error("settings: the setting {0} doesn't exist")]
    #[status(404)]
    SettingMissing(String),
}
