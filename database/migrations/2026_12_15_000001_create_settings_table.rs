use laravel::db::Transaction;

use crate::{KeyType, SettingsConfig};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let key_type = laravel::config().section::<SettingsConfig>().key_type;

    tx.schema()
        .create("settings", |table| {
            table.id();
            table.string("group");
            table.string("name");
            table.json("payload");
            table.boolean("locked").default(false);
            table.string("settable_type").nullable();
            match key_type {
                KeyType::Int => {
                    table.big_integer("settable_id").nullable();
                }
                KeyType::Uuid => {
                    table.uuid("settable_id").nullable();
                }
                KeyType::String => {
                    table.string("settable_id").nullable();
                }
            }
            table.timestamps();

            table.unique(["group", "name", "settable_type", "settable_id"]);
            table.index(["settable_type", "settable_id"]);
        })
        .await
}
