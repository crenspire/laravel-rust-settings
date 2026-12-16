use crenspire_settings::SettingsMigrator;
use laravel::db::Transaction;

use crate::common::Mail;

pub async fn migrate(_tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let settings = SettingsMigrator::new();
    settings.add("mail.from_address", "hello@example.com").await?;

    settings.seed_defaults::<Mail>().await
}
