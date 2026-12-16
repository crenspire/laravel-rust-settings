//! Settings migrations: adding, renaming, and deleting stored settings inside normal migrations.

use laravel::db::{self, Condition, Values, col};
use serde::Serialize;
use serde_json::Value;

use crate::config::SettingsConfig;
use crate::error::SettingsError;
use crate::group::{SettingsGroup, defaults_of};
use crate::repository::{TABLE, decode, encode, insert, rows_of};
use crate::scope::Scope;

/// Adds, renames, updates, and deletes stored settings from an application's migrations, as
/// spatie/laravel-settings' settings migrations do. Its queries run on the migration's
/// connection, so they join the migration's transaction:
///
/// ```ignore
/// // database/migrations/2026_12_16_090000_add_general_settings.rs
/// use crenspire_settings::SettingsMigrator;
/// use laravel::db::Transaction;
///
/// pub async fn migrate(_tx: &mut Transaction<'_>) -> laravel::Result<()> {
///     let settings = SettingsMigrator::new();
///     settings.add("general.site_name", "Acme").await?;
///     settings.add_encrypted("general.api_key", "").await?;
///     settings.rename("general.title", "general.site_title").await?;
///
///     Ok(())
/// }
/// ```
///
/// Keys name a group and a setting, separated by the first dot. `add`, `update`, `lock`, and
/// `unlock` change the rows of the migrator's scope (the global settings unless
/// [`for_scope`](Self::for_scope) names a model); `rename`, `delete`, `rename_group`, and
/// `delete_group` change the rows of every scope. The migrator doesn't touch the cache, so run
/// `settings:clear-cache` after migrating when the cache is on.
#[derive(Debug, Clone, Default)]
pub struct SettingsMigrator {
    scope: Scope,
}

/// Splits `group.name`.
fn split(key: &str) -> Result<(&str, &str), SettingsError> {
    match key.split_once('.') {
        Some((group, name)) if !group.is_empty() && !name.is_empty() => Ok((group, name)),
        _ => Err(SettingsError::InvalidMigrationKey(key.to_owned())),
    }
}

impl SettingsMigrator {
    /// A migrator of the global settings.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A migrator that adds and updates the settings of `scope`.
    #[must_use]
    pub fn for_scope(scope: Scope) -> Self {
        Self { scope }
    }

    fn row(&self, config: &SettingsConfig, group: &str, name: &str) -> laravel::Result<Condition> {
        Ok(rows_of(config, group, &self.scope)? & col("name").eq(name.to_owned()))
    }

    /// Whether the setting `key` has a row in the migrator's scope.
    ///
    /// # Errors
    ///
    /// Fails for a malformed key or a failed query.
    pub async fn exists(&self, key: &str) -> laravel::Result<bool> {
        let (group, name) = split(key)?;
        let config = SettingsConfig::current();

        db::table(TABLE).filter(self.row(&config, group, name)?).exists().await
    }

    /// Adds the setting `key` with `value`.
    ///
    /// # Errors
    ///
    /// Fails with [`SettingsError::SettingExists`] when the setting has a row.
    pub async fn add(&self, key: &str, value: impl Serialize) -> laravel::Result<()> {
        self.add_value(key, serde_json::to_value(value)?, false).await
    }

    /// Adds the setting `key` with `value` encrypted with the application's `APP_KEY`, for a
    /// setting the group lists in [`SettingsGroup::encrypted`].
    ///
    /// # Errors
    ///
    /// Fails with [`SettingsError::SettingExists`] when the setting has a row.
    pub async fn add_encrypted(&self, key: &str, value: impl Serialize) -> laravel::Result<()> {
        self.add_value(key, serde_json::to_value(value)?, true).await
    }

    async fn add_value(&self, key: &str, value: Value, encrypted: bool) -> laravel::Result<()> {
        if self.exists(key).await? {
            return Err(SettingsError::SettingExists(key.to_owned()).into());
        }
        let (group, name) = split(key)?;
        let config = SettingsConfig::current();

        insert(&config, group, name, &encode(&value, encrypted)?, false, &self.scope).await
    }

    /// Replaces the value of the setting `key` with what `update` returns for its current value.
    ///
    /// # Errors
    ///
    /// Fails with [`SettingsError::SettingMissing`] when the setting has no row, or with
    /// `update`'s error.
    pub async fn update(&self, key: &str, update: impl FnOnce(Value) -> laravel::Result<Value>) -> laravel::Result<()> {
        self.update_value(key, false, update).await
    }

    /// [`update`](Self::update) for an encrypted setting: `update` receives the decrypted value,
    /// and its result is encrypted again.
    ///
    /// # Errors
    ///
    /// As [`update`](Self::update).
    pub async fn update_encrypted(
        &self,
        key: &str,
        update: impl FnOnce(Value) -> laravel::Result<Value>,
    ) -> laravel::Result<()> {
        self.update_value(key, true, update).await
    }

    async fn update_value(
        &self,
        key: &str,
        encrypted: bool,
        update: impl FnOnce(Value) -> laravel::Result<Value>,
    ) -> laravel::Result<()> {
        let (group, name) = split(key)?;
        let config = SettingsConfig::current();
        let payloads: Vec<Value> = db::table(TABLE)
            .filter(self.row(&config, group, name)?)
            .pluck("payload")
            .await?;
        let Some(payload) = payloads.first() else {
            return Err(SettingsError::SettingMissing(key.to_owned()).into());
        };
        let value = update(decode(group, name, payload, encrypted)?)?;
        db::table(TABLE)
            .filter(self.row(&config, group, name)?)
            .update(
                Values::new()
                    .set("payload", db::Value::json(encode(&value, encrypted)?))
                    .set("updated_at", laravel::now()),
            )
            .await?;

        Ok(())
    }

    /// Renames the setting `from` to `to` in every scope. The keys may name different groups,
    /// to move a setting.
    ///
    /// # Errors
    ///
    /// Fails with [`SettingsError::SettingMissing`] when `from` has no row, or
    /// [`SettingsError::SettingExists`] when `to` has one.
    pub async fn rename(&self, from: &str, to: &str) -> laravel::Result<()> {
        let (from_group, from_name) = split(from)?;
        let (to_group, to_name) = split(to)?;
        let taken = db::table(TABLE)
            .filter(col("group").eq(to_group.to_owned()) & col("name").eq(to_name.to_owned()))
            .exists()
            .await?;
        if taken {
            return Err(SettingsError::SettingExists(to.to_owned()).into());
        }
        let renamed = db::table(TABLE)
            .filter(col("group").eq(from_group.to_owned()) & col("name").eq(from_name.to_owned()))
            .update(
                Values::new()
                    .set("group", to_group.to_owned())
                    .set("name", to_name.to_owned())
                    .set("updated_at", laravel::now()),
            )
            .await?;
        if renamed == 0 {
            return Err(SettingsError::SettingMissing(from.to_owned()).into());
        }

        Ok(())
    }

    /// Deletes the setting `key` in every scope. Deleting a setting without rows does nothing.
    ///
    /// # Errors
    ///
    /// Fails for a malformed key or a failed query.
    pub async fn delete(&self, key: &str) -> laravel::Result<()> {
        let (group, name) = split(key)?;
        db::table(TABLE)
            .filter(col("group").eq(group.to_owned()) & col("name").eq(name.to_owned()))
            .delete()
            .await?;

        Ok(())
    }

    /// Moves every setting of the group `from` to the group `to`.
    ///
    /// # Errors
    ///
    /// Fails when `to` is empty or has a dot, or the query fails.
    pub async fn rename_group(&self, from: &str, to: &str) -> laravel::Result<()> {
        if to.is_empty() || to.contains('.') {
            return Err(SettingsError::InvalidMigrationKey(to.to_owned()).into());
        }
        db::table(TABLE)
            .filter(col("group").eq(from.to_owned()))
            .update(
                Values::new()
                    .set("group", to.to_owned())
                    .set("updated_at", laravel::now()),
            )
            .await?;

        Ok(())
    }

    /// Deletes every setting of the group.
    ///
    /// # Errors
    ///
    /// Fails when the query fails.
    pub async fn delete_group(&self, group: &str) -> laravel::Result<()> {
        db::table(TABLE)
            .filter(col("group").eq(group.to_owned()))
            .delete()
            .await?;

        Ok(())
    }

    /// Locks the setting `key` in the migrator's scope.
    ///
    /// # Errors
    ///
    /// Fails with [`SettingsError::SettingMissing`] when the setting has no row.
    pub async fn lock(&self, key: &str) -> laravel::Result<()> {
        self.set_locked(key, true).await
    }

    /// Unlocks the setting `key` in the migrator's scope.
    ///
    /// # Errors
    ///
    /// Fails with [`SettingsError::SettingMissing`] when the setting has no row.
    pub async fn unlock(&self, key: &str) -> laravel::Result<()> {
        self.set_locked(key, false).await
    }

    async fn set_locked(&self, key: &str, locked: bool) -> laravel::Result<()> {
        let (group, name) = split(key)?;
        let config = SettingsConfig::current();
        let changed = db::table(TABLE)
            .filter(self.row(&config, group, name)?)
            .update(Values::new().set("locked", locked).set("updated_at", laravel::now()))
            .await?;
        if changed == 0 {
            return Err(SettingsError::SettingMissing(key.to_owned()).into());
        }

        Ok(())
    }

    /// Stores the defaults of the group `S` for each of its settings that has no row in the
    /// migrator's scope, leaving stored settings alone.
    ///
    /// ```ignore
    /// pub async fn migrate(_tx: &mut Transaction<'_>) -> laravel::Result<()> {
    ///     SettingsMigrator::new().seed_defaults::<GeneralSettings>().await
    /// }
    /// ```
    ///
    /// # Errors
    ///
    /// Fails when the group doesn't serialize to an object, encryption fails, or a query fails.
    pub async fn seed_defaults<S: SettingsGroup>(&self) -> laravel::Result<()> {
        let config = SettingsConfig::current();
        let stored: Vec<String> = db::table(TABLE)
            .filter(rows_of(&config, S::group(), &self.scope)?)
            .pluck("name")
            .await?;
        for (name, value) in defaults_of::<S>()? {
            if stored.contains(&name) {
                continue;
            }
            let payload = encode(&value, S::encrypted().contains(&name.as_str()))?;
            insert(&config, S::group(), &name, &payload, false, &self.scope).await?;
        }

        Ok(())
    }
}
