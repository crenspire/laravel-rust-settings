#![allow(dead_code)]

use crenspire_settings::{SettingsGroup, SettingsServiceProvider};
use laravel::foundation::ApplicationBuilder;
use laravel::model::model;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

laravel::db::migrations!(pub fn test_migrations = "tests/migrations");

/// The test application's user model, which owns preferences.
#[model]
pub struct User {
    pub id: i64,
    pub name: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// The application's general settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct General {
    pub site_name: String,
    pub active: bool,
    pub theme: String,
    pub api_key: String,
    pub tags: Vec<String>,
}

impl Default for General {
    fn default() -> Self {
        Self {
            site_name: "Acme".into(),
            active: true,
            theme: "light".into(),
            api_key: String::new(),
            tags: vec!["default".into()],
        }
    }
}

impl SettingsGroup for General {
    fn group() -> &'static str {
        "general"
    }

    fn encrypted() -> &'static [&'static str] {
        &["api_key"]
    }

    async fn check(&self) -> laravel::Result<()> {
        if self.site_name.is_empty() {
            return Err(laravel::abort_with(422, "The site name is required."));
        }

        Ok(())
    }
}

/// A group without defaults of its own, seeded by a test migration.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Mail {
    pub from_address: String,
    pub from_name: String,
}

impl SettingsGroup for Mail {
    fn group() -> &'static str {
        "mail"
    }
}

/// Per-user settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Preferences {
    pub theme: String,
    pub language: String,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            language: "en".into(),
        }
    }
}

impl SettingsGroup for Preferences {
    fn group() -> &'static str {
        "preferences"
    }
}

/// The provider, listing the test groups.
pub fn provider() -> SettingsServiceProvider {
    SettingsServiceProvider::new()
        .group::<General>()
        .group::<Mail>()
        .group::<Preferences>()
}

pub fn configure() -> ApplicationBuilder {
    configure_with(provider())
}

/// The test application, installing the package with `provider`.
pub fn configure_with(provider: SettingsServiceProvider) -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env("DATABASE_URL", "sqlite::memory:")
        .with_providers(|providers| {
            providers.add(provider);
        })
        .with_migrations(test_migrations())
        .refresh_database()
}

pub fn create() -> Application {
    configure().create()
}

pub fn with_cache() -> Application {
    configure().with_env("SETTINGS_CACHE_ENABLED", "true").create()
}
