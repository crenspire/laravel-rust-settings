# Settings for Laravel Rust

<!-- crenspire:header -->
![Laravel Rust 0.4](https://img.shields.io/badge/Laravel%20Rust-0.4-ff2d20) ![Rust 1.99+](https://img.shields.io/badge/rust-1.99%2B-dea584) [![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

Also available for Laravel Go: [crenspire/laravel-go-settings](https://github.com/crenspire/laravel-go-settings).

<!-- crenspire:docs -->
**Documentation:** [crenspire.github.io/laravel-rust-settings](https://crenspire.github.io/laravel-rust-settings/)

Typed, database-backed application settings for [Laravel Rust](https://laravel.com/rust), in the spirit of [spatie/laravel-settings](https://github.com/spatie/laravel-settings). Each group of settings is a Rust struct; each field is one row in a `settings` table, stored as JSON.

> [!WARNING]
> This crate targets Laravel Rust **0.3**, which is a beta. It may break with framework releases.

It is the Rust counterpart of the Go package `github.com/crenspire/laravel-go-settings`: same table, columns, environment variables, and command names, so both stacks can share a database. Encrypted values use Laravel's shared payload format, so either stack can read the other's.

## Installation

```shell
cargo add crenspire-settings
```

Until the crate is published on crates.io, add it from GitHub instead:

```shell
cargo add crenspire-settings --git https://github.com/crenspire/laravel-rust-settings
```

Register the provider, and list your groups, in `src/app.rs`:

```rust
use crenspire_settings::SettingsServiceProvider;

Application::configure()
    .with_providers(|providers| {
        providers.add(SettingsServiceProvider::new().group::<GeneralSettings>());
    })
```

The provider registers a migration that creates the `settings` table, so run `laravel migrate`.

| Column | Type |
| --- | --- |
| `id` | big integer |
| `group`, `name` | string |
| `payload` | JSON |
| `locked` | boolean, default `false` |
| `settable_type` | nullable string (a model's morph name) |
| `settable_id` | nullable big integer, UUID, or string (`SETTINGS_KEY_TYPE`) |
| `created_at`, `updated_at` | timestamps |

The unique index is `(group, name, settable_type, settable_id)`. Most databases treat `NULL`s as distinct in unique indexes, so the package keeps one global row per setting by updating existing rows rather than inserting.

## Configuration

| Variable | Default | Description |
| --- | --- | --- |
| `SETTINGS_CACHE_ENABLED` | `false` | Keep each group's stored values in the cache. |
| `SETTINGS_CACHE_STORE` | the default store | The cache store to use, such as `redis`. |
| `SETTINGS_CACHE_TTL` | `86400` | How long cached values live, in seconds. |
| `SETTINGS_CACHE_PREFIX` | `settings` | The start of every cache key. |
| `SETTINGS_KEY_TYPE` | `int` | The type of `settable_id`: `int`, `uuid`, or `string`. |
| `SETTINGS_INHERIT_GLOBAL` | `true` | Fill a model's missing settings from the global settings. |

Override them in code with `config.section_mut::<SettingsConfig>()` inside `with_config`.

## Defining settings

```rust
use crenspire_settings::SettingsGroup;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneralSettings {
    pub site_name: String,
    pub active: bool,
    pub api_key: String,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self { site_name: "Acme".into(), active: true, api_key: String::new() }
    }
}

impl SettingsGroup for GeneralSettings {
    fn group() -> &'static str {
        "general"
    }

    fn encrypted() -> &'static [&'static str] {
        &["api_key"]
    }

    async fn check(&self) -> laravel::Result<()> {
        // For example, run a `#[derive(Validate)]`'s rules:
        // laravel::validation::Validate::validate(self).await?;
        Ok(())
    }
}
```

`Default` (or an overridden `defaults()`) gives the value of every setting without a row. A setting's name is its serialized field name.

## Usage

```rust
let mut general = GeneralSettings::load().await?;
general.site_name = "Acme Inc.".into();
general.save().await?;                       // skips locked settings

GeneralSettings::set("active", false).await?; // one setting, type-checked

GeneralSettings::lock("site_name").await?;    // save skips it, set fails with 423
let locked = GeneralSettings::locked().await?;
GeneralSettings::unlock("site_name").await?;
```

Errors are `SettingsError` values inside `laravel::Error` (`error.downcast_ref::<SettingsError>()`): `UnknownSetting` (404), `InvalidValue` (422), `Locked` (423), and others.

### Model settings

```rust
use crenspire_settings::Scope;

let scope = Scope::of(&user);                 // morph name + key
let prefs = Preferences::load_for(&scope).await?;
Preferences::set_for(&scope, "theme", "dark").await?;
```

`Scope::new("tenant", id)` builds a scope from a key. With `SETTINGS_INHERIT_GLOBAL` on, a model's missing settings come from the global settings, then the defaults.

### Caching

With `SETTINGS_CACHE_ENABLED=true`, each group's rows per scope are cached under `settings:<group>` or `settings:<group>:<morph>:<key>`. Saving, setting, locking, and unlocking forget the cache once their transaction commits. After changing the table another way, call `GeneralSettings::forget_cache()` or run `settings:clear-cache`.

## Settings migrations

```rust
// database/migrations/2026_12_16_090000_add_general_settings.rs
use crenspire_settings::SettingsMigrator;
use laravel::db::Transaction;

pub async fn migrate(_tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let settings = SettingsMigrator::new();
    settings.add("general.site_name", "Acme").await?;
    settings.add_encrypted("general.api_key", "").await?;
    settings.rename("general.title", "general.site_title").await?;
    settings.update("general.theme", |_current| Ok(serde_json::json!("dark"))).await?;
    settings.delete("general.legacy_flag").await?;
    settings.seed_defaults::<GeneralSettings>().await
}
```

`add`, `update`, `lock`, and `unlock` act on the migrator's scope (`SettingsMigrator::for_scope(scope)` for a model's); `rename`, `delete`, `rename_group`, and `delete_group` act on every scope. Migrations don't touch the cache: run `settings:clear-cache` after migrating when it's on.

## Events

`save` and `set` dispatch `SettingsSaved { group, scope, names, settings }` (`settings` is the saved group as JSON):

```rust
#[listener]
pub async fn clear_home(event: Event<SettingsSaved>) -> laravel::Result<()> {
    if event.group == "general" {
        laravel::cache::forget("home").await?;
    }
    Ok(())
}
```

## Commands

```shell
laravel settings:list
laravel settings:list --group=general
laravel settings:clear-cache
laravel settings:clear-cache general
```

## Testing

```shell
cargo test
```

The tests use SQLite in memory with `refresh_database`.

## Roadmap

- A context-carried default scope (for example, set by a tenancy middleware).
- A derive macro for `SettingsGroup` with `#[settings(encrypted)]` field attributes.
- A `make:settings` generator.

## More packages

This package is one of crenspire's community packages for Laravel Rust. See them all at [github.com/crenspire](https://github.com/crenspire).

## License

MIT. See [LICENSE](LICENSE).
