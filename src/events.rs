//! The events the package dispatches.

use laravel::event::Event;

use crate::scope::Scope;

/// Dispatched after [`save`](crate::SettingsGroup::save) or [`set`](crate::SettingsGroup::set)
/// stores settings. Inside a transaction, its listeners run once the transaction commits.
///
/// ```ignore
/// #[listener]
/// pub async fn clear_home_page(event: Event<SettingsSaved>) -> laravel::Result<()> {
///     if event.group == "general" {
///         laravel::cache::forget("home").await?;
///     }
///     Ok(())
/// }
/// ```
#[derive(Debug, Clone, Event)]
pub struct SettingsSaved {
    /// The name of the saved group.
    pub group: String,
    /// Who the settings belong to.
    pub scope: Scope,
    /// The settings that were written. Locked settings that `save` skipped aren't among them.
    pub names: Vec<String>,
    /// The saved group, serialized to JSON.
    pub settings: serde_json::Value,
}
