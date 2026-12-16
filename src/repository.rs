//! Reading and writing the `settings` table, with the cache in front of reads.

use std::collections::BTreeMap;

use laravel::cache::Repository;
use laravel::db::{self, Condition, Values, col};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::config::SettingsConfig;
use crate::error::SettingsError;
use crate::events::SettingsSaved;
use crate::group::{SettingsGroup, defaults_of, object_of};
use crate::scope::Scope;

/// The settings table.
pub const TABLE: &str = "settings";

/// One stored setting, as the package reads and caches it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, db::FromRow)]
pub(crate) struct Stored {
    pub(crate) name: String,
    pub(crate) payload: Value,
    pub(crate) locked: bool,
}

/// The rows of one group and scope, by setting name.
pub(crate) type Rows = BTreeMap<String, Stored>;

/// The condition matching the rows of `group` in `scope`.
pub(crate) fn rows_of(config: &SettingsConfig, group: &str, scope: &Scope) -> laravel::Result<Condition> {
    let condition = col("group").eq(group.to_owned());
    Ok(match scope.morph() {
        None => condition & col("settable_type").is_null() & col("settable_id").is_null(),
        Some(morph) => {
            condition
                & col("settable_type").eq(morph.to_owned())
                & col("settable_id").eq(scope.key_value(config.key_type)?)
        }
    })
}

/// Reads the rows of `group` in `scope` from the database.
pub(crate) async fn fetch(config: &SettingsConfig, group: &str, scope: &Scope) -> laravel::Result<Rows> {
    let found: Vec<Stored> = db::table(TABLE)
        .select(["name", "payload", "locked"])
        .filter(rows_of(config, group, scope)?)
        .get()
        .await?;

    Ok(found.into_iter().map(|row| (row.name.clone(), row)).collect())
}

/// Reads the rows of `group` in `scope`, from the cache when it's on.
async fn rows(config: &SettingsConfig, group: &str, scope: &Scope) -> laravel::Result<Rows> {
    if !config.cache_enabled {
        return fetch(config, group, scope).await;
    }

    cache(config)?
        .remember(&cache_key(config, group, scope), config.cache_ttl, || {
            fetch(config, group, scope)
        })
        .await
}

/// The cache store that keeps the package's values.
pub(crate) fn cache(config: &SettingsConfig) -> laravel::Result<Repository> {
    match &config.cache_store {
        Some(store) => laravel::cache::store(store),
        None => laravel::cache::manager().default_store(),
    }
}

/// The cache key of `group`'s values in `scope`, such as `settings:general` or
/// `settings:preferences:user:42`.
pub(crate) fn cache_key(config: &SettingsConfig, group: &str, scope: &Scope) -> String {
    match (scope.morph(), scope.key()) {
        (Some(morph), Some(key)) => format!("{}:{group}:{morph}:{key}", config.cache_prefix),
        _ => format!("{}:{group}", config.cache_prefix),
    }
}

/// Forgets the cached values of `group` in `scope`, when the cache is on.
pub(crate) async fn forget_cache(group: &'static str, scope: Scope) -> laravel::Result<()> {
    forget_with(&SettingsConfig::current(), group, &scope).await
}

async fn forget_with(config: &SettingsConfig, group: &str, scope: &Scope) -> laravel::Result<()> {
    if config.cache_enabled {
        cache(config)?.forget(&cache_key(config, group, scope)).await?;
    }

    Ok(())
}

/// Encodes `value` as a setting's payload: the value itself, or for an encrypted setting, a JSON
/// string of its encrypted JSON.
pub(crate) fn encode(value: &Value, encrypted: bool) -> laravel::Result<Value> {
    if encrypted {
        Ok(Value::String(laravel::crypt::encrypt(value)?))
    } else {
        Ok(value.clone())
    }
}

/// Decodes a setting's payload into its JSON value, decrypting an encrypted setting.
pub(crate) fn decode(group: &str, name: &str, payload: &Value, encrypted: bool) -> laravel::Result<Value> {
    if !encrypted {
        return Ok(payload.clone());
    }
    let Value::String(ciphertext) = payload else {
        return Err(SettingsError::InvalidValue {
            group: group.to_owned(),
            name: name.to_owned(),
            reason: "it's encrypted, but its stored value isn't a string of ciphertext: save it again".to_owned(),
        }
        .into());
    };

    laravel::crypt::decrypt::<Value>(ciphertext)
}

/// Lays the stored `rows` of the group `S` over `values`.
fn overlay<S: SettingsGroup>(values: &mut Map<String, Value>, rows: &Rows) -> laravel::Result<()> {
    for (name, row) in rows {
        let encrypted = S::encrypted().contains(&name.as_str());
        values.insert(name.clone(), decode(S::group(), name, &row.payload, encrypted)?);
    }

    Ok(())
}

/// Deserializes the group `S` from its settings' values.
fn group_from<S: SettingsGroup>(values: Map<String, Value>, name: &str) -> laravel::Result<S> {
    serde_json::from_value(Value::Object(values)).map_err(|error| {
        SettingsError::InvalidValue {
            group: S::group().to_owned(),
            name: name.to_owned(),
            reason: error.to_string(),
        }
        .into()
    })
}

/// Loads the group `S` of `scope`.
pub(crate) async fn load<S: SettingsGroup>(scope: Scope) -> laravel::Result<S> {
    let config = SettingsConfig::current();
    let mut values = defaults_of::<S>()?;
    if !scope.is_global() && config.inherit_global {
        overlay::<S>(&mut values, &rows(&config, S::group(), &Scope::global()).await?)?;
    }
    overlay::<S>(&mut values, &rows(&config, S::group(), &scope).await?)?;

    group_from(values, "*")
}

/// Saves every setting of `settings` in `scope`, skipping locked ones.
pub(crate) async fn save<S: SettingsGroup>(settings: &S, scope: Scope) -> laravel::Result<()> {
    settings.check().await?;
    let config = SettingsConfig::current();
    let mut writes = Vec::new();
    for (name, value) in object_of(settings)? {
        let payload = encode(&value, S::encrypted().contains(&name.as_str()))?;
        writes.push((name, payload));
    }

    let written = write(&config, S::group(), &scope, writes, true).await?;
    saved::<S>(scope, written, settings).await
}

/// Stores one setting of the group `S` in `scope`.
pub(crate) async fn set<S: SettingsGroup>(
    scope: Scope,
    name: String,
    value: serde_json::Result<Value>,
) -> laravel::Result<()> {
    let invalid = |reason: String| SettingsError::InvalidValue {
        group: S::group().to_owned(),
        name: name.clone(),
        reason,
    };
    let value = value.map_err(|error| invalid(error.to_string()))?;
    if !defaults_of::<S>()?.contains_key(&name) {
        return Err(SettingsError::UnknownSetting {
            group: S::group().to_owned(),
            name,
        }
        .into());
    }

    let current: S = load(scope.clone()).await?;
    let mut values = object_of(&current)?;
    values.insert(name.clone(), value.clone());
    let changed: S = serde_json::from_value(Value::Object(values)).map_err(|error| invalid(error.to_string()))?;
    changed.check().await?;

    let config = SettingsConfig::current();
    let payload = encode(&value, S::encrypted().contains(&name.as_str()))?;
    let written = write(&config, S::group(), &scope, vec![(name, payload)], false).await?;
    saved::<S>(scope, written, &changed).await
}

/// Dispatches `SettingsSaved` for the settings written.
async fn saved<S: SettingsGroup>(scope: Scope, names: Vec<String>, settings: &S) -> laravel::Result<()> {
    if names.is_empty() {
        return Ok(());
    }

    laravel::event::dispatch(SettingsSaved {
        group: S::group().to_owned(),
        scope,
        names,
        settings: serde_json::to_value(settings)?,
    })
    .await
}

/// Stores each of `writes` as a setting of `group` in `scope` in one transaction, updating rows
/// that exist and inserting the others. Locked settings are skipped when `skip_locked` is set,
/// and fail with [`SettingsError::Locked`] otherwise. Returns the names written, and forgets the
/// group's cached values once the transaction commits.
async fn write(
    config: &SettingsConfig,
    group: &'static str,
    scope: &Scope,
    writes: Vec<(String, Value)>,
    skip_locked: bool,
) -> laravel::Result<Vec<String>> {
    let forget_config = config.clone();
    let forget_scope = scope.clone();

    db::transaction(async |tx| {
        let existing = fetch(config, group, scope).await?;
        if !skip_locked
            && let Some((name, _)) = writes
                .iter()
                .find(|(name, _)| existing.get(name).is_some_and(|row| row.locked))
        {
            return Err(SettingsError::Locked {
                group: group.to_owned(),
                name: name.clone(),
                scope: scope.to_string(),
            }
            .into());
        }

        let mut written = Vec::new();
        for (name, payload) in &writes {
            match existing.get(name) {
                Some(row) if row.locked => continue,
                Some(row) => {
                    if &row.payload != payload {
                        db::table(TABLE)
                            .filter(rows_of(config, group, scope)? & col("name").eq(name.clone()))
                            .update(
                                Values::new()
                                    .set("payload", db::Value::json(payload))
                                    .set("updated_at", laravel::now()),
                            )
                            .await?;
                    }
                }
                None => insert(config, group, name, payload, false, scope).await?,
            }
            written.push(name.clone());
        }

        tx.after_commit(move || async move { forget_with(&forget_config, group, &forget_scope).await })
            .await?;

        Ok(written)
    })
    .await
}

/// Inserts a setting's row.
pub(crate) async fn insert(
    config: &SettingsConfig,
    group: &str,
    name: &str,
    payload: &Value,
    locked: bool,
    scope: &Scope,
) -> laravel::Result<()> {
    let now = laravel::now();
    let values = Values::new()
        .set("group", group.to_owned())
        .set("name", name.to_owned())
        .set("payload", db::Value::json(payload))
        .set("locked", locked)
        .set("settable_type", scope.morph().map(str::to_owned))
        .set("settable_id", scope.key_value(config.key_type)?)
        .set("created_at", now.clone())
        .set("updated_at", now);
    db::table(TABLE).insert(values).await?;

    Ok(())
}

/// Locks or unlocks a setting of the group `S` in `scope`.
pub(crate) async fn set_locked<S: SettingsGroup>(scope: Scope, name: String, locked: bool) -> laravel::Result<()> {
    let defaults = defaults_of::<S>()?;
    if !defaults.contains_key(&name) {
        return Err(SettingsError::UnknownSetting {
            group: S::group().to_owned(),
            name,
        }
        .into());
    }
    let config = SettingsConfig::current();
    let current = object_of(&load::<S>(scope.clone()).await?)?;
    let value = current.get(&name).cloned().unwrap_or(Value::Null);
    let payload = encode(&value, S::encrypted().contains(&name.as_str()))?;
    let group = S::group();
    let forget_config = config.clone();
    let forget_scope = scope.clone();

    db::transaction(async |tx| {
        let existing = fetch(&config, group, &scope).await?;
        match existing.get(&name) {
            Some(row) if row.locked != locked => {
                db::table(TABLE)
                    .filter(rows_of(&config, group, &scope)? & col("name").eq(name.clone()))
                    .update(Values::new().set("locked", locked).set("updated_at", laravel::now()))
                    .await?;
            }
            Some(_) => {}
            None if locked => insert(&config, group, &name, &payload, true, &scope).await?,
            None => {}
        }

        tx.after_commit(move || async move { forget_with(&forget_config, group, &forget_scope).await })
            .await
    })
    .await
}

/// Returns the names of the locked settings of the group `S` in `scope`.
pub(crate) async fn locked<S: SettingsGroup>(scope: Scope) -> laravel::Result<Vec<String>> {
    let config = SettingsConfig::current();
    let rows = rows(&config, S::group(), &scope).await?;

    Ok(rows
        .into_values()
        .filter(|row| row.locked)
        .map(|row| row.name)
        .collect())
}
