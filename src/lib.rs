//! Typed, database-backed settings groups for [Laravel Rust](https://laravel.com/rust), in the
//! spirit of [spatie/laravel-settings](https://github.com/spatie/laravel-settings).
//!
//! A settings group is a struct implementing [`SettingsGroup`]; each of its fields is one row of
//! the `settings` table, with its value stored as JSON:
//!
//! ```ignore
//! let mut general = GeneralSettings::load().await?;
//! general.site_name = "Acme Inc.".into();
//! general.save().await?;
//!
//! GeneralSettings::set("active", false).await?;
//! let prefs = Preferences::load_for(&Scope::of(&user)).await?;
//! ```
//!
//! Register [`SettingsServiceProvider`] in `src/app.rs`:
//!
//! ```ignore
//! Application::configure().with_providers(|providers| {
//!     providers.add(crenspire_settings::SettingsServiceProvider::new().group::<GeneralSettings>());
//! })
//! ```
//!
//! This crate targets Laravel Rust 0.3, a beta, and may break with framework releases.
#![deny(missing_docs)]

mod commands;
mod config;
mod error;
mod events;
mod group;
mod migrator;
mod repository;
mod scope;

use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;

pub use crate::config::{KeyType, SettingsConfig};
pub use crate::error::SettingsError;
pub use crate::events::SettingsSaved;
pub use crate::group::{GroupDefinition, SettingsGroup, SettingsGroups};
pub use crate::migrator::SettingsMigrator;
pub use crate::repository::TABLE;
pub use crate::scope::Scope;

laravel::db::migrations!(fn migrations = "database/migrations");

/// The package's service provider: reads [`SettingsConfig`], registers the `settings` table's
/// migration, the `settings:list` and `settings:clear-cache` commands, and the
/// [`SettingsGroups`] listed with [`group`](Self::group), and checks the listed groups at boot.
#[derive(Debug, Clone, Default)]
pub struct SettingsServiceProvider {
    groups: SettingsGroups,
}

impl SettingsServiceProvider {
    /// A provider with no listed groups.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Lists the group `S`. Listing a group again does nothing. See [`SettingsGroups::add`].
    #[must_use]
    pub fn group<S: SettingsGroup>(mut self) -> Self {
        self.groups.add::<S>();
        self
    }
}

impl ServiceProvider for SettingsServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.instance(self.groups.clone());
        app.migrations().add(migrations());
        app.discover(env!("CARGO_CRATE_NAME"));
    }

    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        let config = app.config().section::<SettingsConfig>().clone();
        if config.cache_enabled && config.cache_prefix.trim().is_empty() {
            return Err(laravel::abort_with(
                500,
                "settings: the cache is on but its key prefix is empty: set SETTINGS_CACHE_PREFIX, or leave it unset for `settings`",
            ));
        }
        if config.cache_enabled && config.cache_ttl.is_zero() {
            return Err(laravel::abort_with(
                500,
                "settings: the cache is on but SETTINGS_CACHE_TTL is 0: set it to a number of seconds",
            ));
        }

        let groups = app.resolve::<SettingsGroups>().await?;
        groups
            .check()
            .map_err(|problems| laravel::abort_with(500, format!("settings: {problems}")))
    }
}
