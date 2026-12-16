mod common;

use common::{General, Mail, Preferences, User};
use crenspire_settings::{Scope, SettingsError, SettingsGroup, SettingsMigrator, SettingsSaved, TABLE};
use laravel::db::{self, Values, col};
use laravel::model::create;
use laravel::testing::prelude::*;

async fn payload(group: &str, name: &str) -> laravel::Result<serde_json::Value> {
    let payload: Option<serde_json::Value> = db::table(TABLE)
        .filter(col("group").eq(group.to_owned()) & col("name").eq(name.to_owned()) & col("settable_type").is_null())
        .value("payload")
        .await?;

    Ok(payload.expect("the setting has a row"))
}

async fn count(group: &str) -> laravel::Result<u64> {
    db::table(TABLE).filter(col("group").eq(group.to_owned())).count().await
}

#[laravel::test(app = common::create)]
async fn load_fills_defaults_for_missing_settings() -> laravel::Result<()> {
    let general = General::load().await?;

    assert_eq!(general, General::default());

    Ok(())
}

#[laravel::test(app = common::create)]
async fn save_stores_every_setting_and_load_reads_them_back() -> laravel::Result<()> {
    let mut general = General::load().await?;
    general.site_name = "Acme Inc.".into();
    general.active = false;
    general.api_key = "secret-key".into();
    general.tags = vec!["a".into(), "b".into()];
    general.save().await?;

    assert_eq!(General::load().await?, general);
    assert_eq!(payload("general", "site_name").await?, serde_json::json!("Acme Inc."));
    assert!(!payload("general", "api_key").await?.to_string().contains("secret-key"));
    assert_eq!(count("general").await?, 5);

    general.theme = "dark".into();
    general.save().await?;
    assert_eq!(count("general").await?, 5);
    assert_eq!(payload("general", "theme").await?, serde_json::json!("dark"));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn set_changes_one_setting() -> laravel::Result<()> {
    General::set("theme", "dark").await?;

    let general = General::load().await?;
    assert_eq!(general.theme, "dark");
    assert_eq!(general.site_name, "Acme");
    assert_eq!(count("general").await?, 1);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn set_rejects_unknown_names_wrong_types_and_failed_checks() {
    let error = General::set("missing", "x").await.expect_err("an unknown setting");
    assert!(matches!(
        error.downcast_ref::<SettingsError>(),
        Some(SettingsError::UnknownSetting { .. })
    ));

    let error = General::set("active", "not a bool")
        .await
        .expect_err("a string in a bool");
    assert!(matches!(
        error.downcast_ref::<SettingsError>(),
        Some(SettingsError::InvalidValue { .. })
    ));

    let error = General::set("site_name", "").await.expect_err("an empty site name");
    assert!(error.to_string().contains("site name is required"));
}

#[laravel::test(app = common::create)]
async fn locked_settings_cant_be_changed() -> laravel::Result<()> {
    General::lock("site_name").await?;
    assert_eq!(General::locked().await?, vec!["site_name".to_owned()]);

    let mut general = General::load().await?;
    general.site_name = "Changed".into();
    general.theme = "dark".into();
    general.save().await?;

    let loaded = General::load().await?;
    assert_eq!(loaded.site_name, "Acme");
    assert_eq!(loaded.theme, "dark");

    let error = General::set("site_name", "Changed")
        .await
        .expect_err("a locked setting");
    assert!(matches!(
        error.downcast_ref::<SettingsError>(),
        Some(SettingsError::Locked { .. })
    ));

    General::unlock("site_name").await?;
    General::set("site_name", "Changed").await?;
    assert_eq!(General::load().await?.site_name, "Changed");

    Ok(())
}

#[laravel::test(app = common::create)]
async fn models_have_their_own_settings() -> laravel::Result<()> {
    let taylor = create!(User { name: "Taylor" }).await?;
    let abigail = create!(User { name: "Abigail" }).await?;

    Preferences::set("language", "fr").await?;
    Preferences::set_for(&Scope::of(&taylor), "theme", "dark").await?;

    let prefs = Preferences::load_for(&Scope::of(&taylor)).await?;
    assert_eq!(prefs.theme, "dark");
    assert_eq!(prefs.language, "fr");

    assert_eq!(Preferences::load_for(&Scope::of(&abigail)).await?.theme, "system");
    assert_eq!(Preferences::load().await?.theme, "system");

    let rows = db::table(TABLE)
        .filter(col("settable_type").eq("user") & col("settable_id").eq(taylor.id))
        .count()
        .await?;
    assert_eq!(rows, 1);

    Ok(())
}

fn without_inheritance() -> Application {
    common::configure()
        .with_env("SETTINGS_INHERIT_GLOBAL", "false")
        .create()
}

#[laravel::test(app = without_inheritance)]
async fn inheriting_global_settings_can_be_turned_off() -> laravel::Result<()> {
    let taylor = create!(User { name: "Taylor" }).await?;
    Preferences::set("language", "fr").await?;

    assert_eq!(Preferences::load_for(&Scope::of(&taylor)).await?.language, "en");

    Ok(())
}

#[laravel::test(app = common::with_cache)]
async fn the_cache_is_forgotten_on_save() -> laravel::Result<()> {
    General::set("theme", "dark").await?;
    assert_eq!(General::load().await?.theme, "dark");

    // A write that bypasses the package isn't seen until the cache is forgotten.
    db::table(TABLE)
        .filter(col("group").eq("general") & col("name").eq("theme"))
        .update(Values::new().set("payload", db::Value::json("blue")))
        .await?;
    assert_eq!(General::load().await?.theme, "dark");

    General::forget_cache().await?;
    let mut general = General::load().await?;
    assert_eq!(general.theme, "blue");

    general.site_name = "Saved".into();
    general.save().await?;
    assert_eq!(General::load().await?.site_name, "Saved");

    Ok(())
}

#[laravel::test(app = common::create)]
async fn saving_dispatches_settings_saved() -> laravel::Result<()> {
    let events = laravel::event::fake();

    General::set("theme", "dark").await?;

    events.assert_dispatched_where::<SettingsSaved>(|event| {
        event.group == "general" && event.scope.is_global() && event.names == ["theme"]
    });

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_migrator_changes_stored_settings() -> laravel::Result<()> {
    let mail = Mail::load().await?;
    assert_eq!(mail.from_address, "hello@example.com");
    assert_eq!(payload("mail", "from_name").await?, serde_json::json!(""));

    let migrator = SettingsMigrator::new();
    let error = migrator
        .add("mail.from_address", "other@example.com")
        .await
        .expect_err("an existing setting");
    assert!(matches!(
        error.downcast_ref::<SettingsError>(),
        Some(SettingsError::SettingExists(_))
    ));

    migrator.rename("mail.from_name", "mail.sender").await?;
    assert!(migrator.exists("mail.sender").await?);
    migrator.delete("mail.sender").await?;
    assert!(!migrator.exists("mail.sender").await?);

    migrator
        .update("mail.from_address", |_| Ok(serde_json::json!("updated@example.com")))
        .await?;
    assert_eq!(Mail::load().await?.from_address, "updated@example.com");

    migrator.add_encrypted("general.api_key", "from-migration").await?;
    assert_eq!(General::load().await?.api_key, "from-migration");

    let error = migrator
        .rename("mail.missing", "mail.other")
        .await
        .expect_err("a missing setting");
    assert!(matches!(
        error.downcast_ref::<SettingsError>(),
        Some(SettingsError::SettingMissing(_))
    ));

    Ok(())
}
