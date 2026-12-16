mod common;

use common::General;
use crenspire_settings::SettingsGroup;
use laravel::testing::prelude::*;
use serde::{Deserialize, Serialize};

#[laravel::test(app = common::with_cache)]
async fn settings_list_shows_stored_settings_and_defaults(app: Application) -> laravel::Result<()> {
    General::set("api_key", "secret-key").await?;
    General::set("theme", "dark").await?;

    app.command("settings:list")
        .await
        .assert_successful()
        .assert_output_contains("general")
        .assert_output_contains("\"dark\"")
        .assert_output_contains("(encrypted)")
        .assert_output_contains("from_address")
        .assert_output_missing("secret-key");

    app.command("settings:list --group=mail")
        .await
        .assert_successful()
        .assert_output_missing("theme");

    Ok(())
}

#[laravel::test(app = common::with_cache)]
async fn settings_clear_cache_forgets_cached_groups(app: Application) -> laravel::Result<()> {
    General::set("theme", "dark").await?;
    General::load().await?;

    app.command("settings:clear-cache")
        .await
        .assert_successful()
        .assert_error_output_contains("Forgot the cached settings");

    Ok(())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Duplicate {
    value: String,
}

impl SettingsGroup for Duplicate {
    fn group() -> &'static str {
        "general"
    }
}

#[laravel::test]
async fn two_groups_with_one_name_stop_the_application() {
    let error = common::configure_with(common::provider().group::<Duplicate>())
        .create()
        .boot()
        .await
        .expect_err("booting should fail")
        .to_string();

    assert!(error.contains("two groups use the name `general`"), "{error}");
}

#[test]
fn an_invalid_key_type_stops_the_application() {
    let error = common::configure()
        .with_env("SETTINGS_KEY_TYPE", "bigint")
        .try_create()
        .err()
        .expect("an unknown key type should stop the application");

    assert!(error.to_string().contains("SETTINGS_KEY_TYPE"), "got {error}");
}
