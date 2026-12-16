//! The `settings:list` and `settings:clear-cache` commands.

use std::collections::BTreeSet;
use std::fmt::Display;

use laravel::console::{Console, command};
use laravel::container::Inject;
use laravel::db::{self, Decode, col};
use laravel::str::Uuid;
use serde_json::Value;

use crate::config::{KeyType, SettingsConfig};
use crate::group::SettingsGroups;
use crate::repository::{TABLE, cache, cache_key};
use crate::scope::Scope;

/// A stored row as the commands read it, with its scope as text.
struct Listed {
    group: String,
    name: String,
    payload: Value,
    locked: bool,
    scope: Scope,
}

/// Reads the rows of the settings table, decoding `settable_id` as `K`.
async fn listed<K: Decode + Display + Send + 'static>(group: Option<&str>) -> laravel::Result<Vec<Listed>> {
    let mut query = db::table(TABLE).select(["group", "name", "payload", "locked", "settable_type", "settable_id"]);
    if let Some(group) = group {
        query = query.filter(col("group").eq(group.to_owned()));
    }
    let rows: Vec<(String, String, Value, bool, Option<String>, Option<K>)> =
        query.order_by("group").order_by("name").get().await?;

    Ok(rows
        .into_iter()
        .map(|(group, name, payload, locked, morph, key)| Listed {
            group,
            name,
            payload,
            locked,
            scope: match (morph, key) {
                (Some(morph), Some(key)) => Scope::new(morph, key),
                _ => Scope::global(),
            },
        })
        .collect())
}

/// Reads the rows of the settings table with the configured key type.
async fn all_rows(config: &SettingsConfig, group: Option<&str>) -> laravel::Result<Vec<Listed>> {
    match config.key_type {
        KeyType::Int => listed::<i64>(group).await,
        KeyType::Uuid => listed::<Uuid>(group).await,
        KeyType::String => listed::<String>(group).await,
    }
}

/// Cuts long values for the table.
fn shorten(value: &str) -> String {
    const LIMIT: usize = 60;
    if value.chars().count() > LIMIT {
        let cut: String = value.chars().take(LIMIT - 1).collect();
        format!("{cut}…")
    } else {
        value.to_owned()
    }
}

/// List the stored settings, with the defaults of listed groups' missing settings.
#[command("settings:list")]
pub async fn list(
    /// Only list the settings of this group.
    #[arg(long)]
    group: Option<String>,
    console: &mut Console,
    groups: Inject<SettingsGroups>,
) -> laravel::Result<()> {
    let config = SettingsConfig::current();
    let rows = all_rows(&config, group.as_deref()).await?;

    let mut stored = BTreeSet::new();
    let mut table = Vec::new();
    for row in rows {
        let encrypted = groups
            .get(&row.group)
            .is_some_and(|definition| definition.is_encrypted(&row.name));
        let value = if encrypted {
            "(encrypted)".to_owned()
        } else {
            row.payload.to_string()
        };
        if row.scope.is_global() {
            stored.insert((row.group.clone(), row.name.clone()));
        }
        table.push([
            row.group,
            row.name,
            row.scope.to_string(),
            if row.locked { "yes" } else { "no" }.to_owned(),
            shorten(&value),
        ]);
    }

    for definition in groups.all() {
        if group.as_deref().is_some_and(|group| group != definition.name()) {
            continue;
        }
        for (name, value) in definition.defaults()? {
            if stored.contains(&(definition.name().to_owned(), name.clone())) {
                continue;
            }
            let value = if definition.is_encrypted(&name) {
                "(encrypted)".to_owned()
            } else {
                value.to_string()
            };
            table.push([
                definition.name().to_owned(),
                name,
                "default".to_owned(),
                "no".to_owned(),
                shorten(&value),
            ]);
        }
    }

    if table.is_empty() {
        console.info("There are no settings yet.");
        return Ok(());
    }
    table.sort_by(|a, b| a[0].cmp(&b[0]));
    console.table(["Group", "Name", "Scope", "Locked", "Value"], table);

    Ok(())
}

/// Forget the cached settings of every group and scope, or of one group.
#[command("settings:clear-cache")]
pub async fn clear_cache(
    /// Only forget this group's settings.
    group: Option<String>,
    console: &mut Console,
    groups: Inject<SettingsGroups>,
) -> laravel::Result<()> {
    let config = SettingsConfig::current();
    if !config.cache_enabled {
        console.info("The settings cache is off (SETTINGS_CACHE_ENABLED), so there is nothing to clear.");
        return Ok(());
    }

    let mut keys = BTreeSet::new();
    for row in all_rows(&config, group.as_deref()).await? {
        keys.insert(cache_key(&config, &row.group, &row.scope));
    }
    for definition in groups.all() {
        if group.as_deref().is_none_or(|group| group == definition.name()) {
            keys.insert(cache_key(&config, definition.name(), &Scope::global()));
        }
    }

    let store = cache(&config)?;
    for key in &keys {
        store.forget(key).await?;
    }
    console.success(format!("Forgot the cached settings of {} group(s).", keys.len()));

    Ok(())
}
