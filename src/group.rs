//! Settings groups: the structs whose fields are an application's settings.

use std::any::TypeId;
use std::future::Future;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::error::SettingsError;
use crate::scope::Scope;

/// A group of settings: a struct whose fields are its settings, each stored as one row of the
/// `settings` table with its value as JSON.
///
/// Derive `Serialize`, `Deserialize`, and `Default` (which gives the defaults of settings that
/// have no row yet), then implement the trait. Only [`group`](Self::group) is required:
///
/// ```ignore
/// use crenspire_settings::SettingsGroup;
/// use serde::{Deserialize, Serialize};
///
/// #[derive(Debug, Clone, Serialize, Deserialize)]
/// pub struct GeneralSettings {
///     pub site_name: String,
///     pub active: bool,
///     pub api_key: String,
/// }
///
/// impl Default for GeneralSettings {
///     fn default() -> Self {
///         Self { site_name: "Acme".into(), active: true, api_key: String::new() }
///     }
/// }
///
/// impl SettingsGroup for GeneralSettings {
///     fn group() -> &'static str {
///         "general"
///     }
///
///     fn encrypted() -> &'static [&'static str] {
///         &["api_key"]
///     }
/// }
///
/// let mut general = GeneralSettings::load().await?;
/// general.site_name = "Acme Inc.".into();
/// general.save().await?;
/// GeneralSettings::set("active", false).await?;
/// ```
///
/// A setting's name is its serialized field name, so `#[serde(rename = "..")]` renames it. The
/// struct must serialize to a JSON object.
pub trait SettingsGroup: Serialize + DeserializeOwned + Default + Send + Sync + 'static {
    /// The group's name, which every row of the group stores in the `group` column, such as
    /// `general`. It must not contain a dot.
    fn group() -> &'static str;

    /// The names of the settings stored encrypted with the application's `APP_KEY`.
    #[must_use]
    fn encrypted() -> &'static [&'static str] {
        &[]
    }

    /// The values of settings that have no row yet. [`Default::default`] unless overridden.
    #[must_use]
    fn defaults() -> Self {
        Self::default()
    }

    /// Checks the group before [`save`](Self::save) or [`set`](Self::set) writes it. Accepts
    /// every value unless overridden; to run a `#[derive(Validate)]` struct's rules:
    ///
    /// ```ignore
    /// async fn check(&self) -> laravel::Result<()> {
    ///     laravel::validation::Validate::validate(self).await?;
    ///     Ok(())
    /// }
    /// ```
    fn check(&self) -> impl Future<Output = laravel::Result<()>> + Send {
        std::future::ready(Ok::<(), laravel::Error>(()))
    }

    /// Loads the application's global settings of this group: each setting's stored value, or
    /// its default when it has no row.
    fn load() -> impl Future<Output = laravel::Result<Self>> {
        crate::repository::load::<Self>(Scope::global())
    }

    /// Loads the settings of this group that belong to `scope`, such as a user's. With
    /// `SETTINGS_INHERIT_GLOBAL` on, settings the model doesn't have come from the global
    /// settings before the defaults.
    fn load_for(scope: &Scope) -> impl Future<Output = laravel::Result<Self>> {
        crate::repository::load::<Self>(scope.clone())
    }

    /// Stores every setting of this value as the global settings, skipping locked settings,
    /// and dispatches [`SettingsSaved`](crate::SettingsSaved).
    fn save(&self) -> impl Future<Output = laravel::Result<()>> {
        crate::repository::save(self, Scope::global())
    }

    /// Stores every setting of this value as the settings of `scope`, as [`save`](Self::save)
    /// does.
    fn save_for(&self, scope: &Scope) -> impl Future<Output = laravel::Result<()>> {
        crate::repository::save(self, scope.clone())
    }

    /// Stores one global setting, given by its name, and dispatches
    /// [`SettingsSaved`](crate::SettingsSaved). Fails with [`SettingsError::UnknownSetting`],
    /// [`SettingsError::InvalidValue`] when the value doesn't fit the field, or
    /// [`SettingsError::Locked`].
    fn set(name: &str, value: impl Serialize) -> impl Future<Output = laravel::Result<()>> {
        crate::repository::set::<Self>(Scope::global(), name.to_owned(), serde_json::to_value(value))
    }

    /// Stores one setting of `scope`, as [`set`](Self::set) does.
    fn set_for(scope: &Scope, name: &str, value: impl Serialize) -> impl Future<Output = laravel::Result<()>> {
        crate::repository::set::<Self>(scope.clone(), name.to_owned(), serde_json::to_value(value))
    }

    /// Locks a global setting, so [`save`](Self::save) skips it and [`set`](Self::set) refuses
    /// to change it. A setting without a row gets one holding its current value.
    fn lock(name: &str) -> impl Future<Output = laravel::Result<()>> {
        crate::repository::set_locked::<Self>(Scope::global(), name.to_owned(), true)
    }

    /// Locks a setting of `scope`, as [`lock`](Self::lock) does.
    fn lock_for(scope: &Scope, name: &str) -> impl Future<Output = laravel::Result<()>> {
        crate::repository::set_locked::<Self>(scope.clone(), name.to_owned(), true)
    }

    /// Unlocks a global setting.
    fn unlock(name: &str) -> impl Future<Output = laravel::Result<()>> {
        crate::repository::set_locked::<Self>(Scope::global(), name.to_owned(), false)
    }

    /// Unlocks a setting of `scope`.
    fn unlock_for(scope: &Scope, name: &str) -> impl Future<Output = laravel::Result<()>> {
        crate::repository::set_locked::<Self>(scope.clone(), name.to_owned(), false)
    }

    /// Returns the names of the locked global settings of this group.
    fn locked() -> impl Future<Output = laravel::Result<Vec<String>>> {
        crate::repository::locked::<Self>(Scope::global())
    }

    /// Returns the names of the locked settings of this group that belong to `scope`.
    fn locked_for(scope: &Scope) -> impl Future<Output = laravel::Result<Vec<String>>> {
        crate::repository::locked::<Self>(scope.clone())
    }

    /// Forgets the cached global values of this group, so the next load reads the database.
    /// Saving through the package forgets them already; call this after changing the
    /// `settings` table some other way.
    fn forget_cache() -> impl Future<Output = laravel::Result<()>> {
        crate::repository::forget_cache(Self::group(), Scope::global())
    }

    /// Forgets the cached values of this group that belong to `scope`.
    fn forget_cache_for(scope: &Scope) -> impl Future<Output = laravel::Result<()>> {
        crate::repository::forget_cache(Self::group(), scope.clone())
    }
}

/// Returns the group's defaults as a map of setting names to JSON values.
pub(crate) fn defaults_of<S: SettingsGroup>() -> Result<Map<String, Value>, SettingsError> {
    object_of::<S>(&S::defaults())
}

/// Returns `value` as a map of setting names to JSON values.
pub(crate) fn object_of<S: SettingsGroup>(value: &S) -> Result<Map<String, Value>, SettingsError> {
    match serde_json::to_value(value) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(other) => Err(SettingsError::InvalidGroup {
            group: S::group().to_owned(),
            reason: format!("it serializes to {other}"),
        }),
        Err(error) => Err(SettingsError::InvalidGroup {
            group: S::group().to_owned(),
            reason: error.to_string(),
        }),
    }
}

/// A group listed with [`SettingsGroups::add`].
#[derive(Debug, Clone)]
pub struct GroupDefinition {
    type_id: TypeId,
    name: &'static str,
    encrypted: &'static [&'static str],
    defaults: fn() -> Result<Map<String, Value>, SettingsError>,
}

impl GroupDefinition {
    /// The group's name.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// The names of the group's encrypted settings.
    #[must_use]
    pub const fn encrypted(&self) -> &'static [&'static str] {
        self.encrypted
    }

    /// Whether the setting called `name` is encrypted.
    #[must_use]
    pub fn is_encrypted(&self, name: &str) -> bool {
        self.encrypted.contains(&name)
    }

    /// The group's defaults, by setting name.
    ///
    /// # Errors
    ///
    /// Fails when the group doesn't serialize to a JSON object.
    pub fn defaults(&self) -> Result<Map<String, Value>, SettingsError> {
        (self.defaults)()
    }
}

/// The application's settings groups. Groups don't need to be listed to be used, but listed
/// groups are checked at boot, show their defaults in `settings:list`, have their encrypted values
/// hidden there, and have their cache forgotten by `settings:clear-cache`.
///
/// List them on the [`SettingsServiceProvider`](crate::SettingsServiceProvider):
///
/// ```ignore
/// use crenspire_settings::SettingsServiceProvider;
///
/// Application::configure().with_providers(|providers| {
///     providers.add(SettingsServiceProvider::new().group::<GeneralSettings>());
/// })
/// ```
#[derive(Debug, Default, Clone)]
pub struct SettingsGroups {
    groups: Vec<GroupDefinition>,
}

impl SettingsGroups {
    /// Lists the group `S`. Listing a group again does nothing.
    pub fn add<S: SettingsGroup>(&mut self) -> &mut Self {
        if !self.groups.iter().any(|group| group.type_id == TypeId::of::<S>()) {
            self.groups.push(GroupDefinition {
                type_id: TypeId::of::<S>(),
                name: S::group(),
                encrypted: S::encrypted(),
                defaults: defaults_of::<S>,
            });
        }

        self
    }

    /// Returns the listed groups, in the order they were listed.
    #[must_use]
    pub fn all(&self) -> &[GroupDefinition] {
        &self.groups
    }

    /// Returns the listed group called `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&GroupDefinition> {
        self.groups.iter().find(|group| group.name == name)
    }

    /// Checks every listed group: a name without dots, defaults that serialize to an object,
    /// encrypted names that are settings, and no two groups with one name.
    pub(crate) fn check(&self) -> Result<(), String> {
        let mut problems = Vec::new();
        for (index, group) in self.groups.iter().enumerate() {
            if group.name.is_empty() || group.name.contains('.') {
                problems.push(format!(
                    "the group name `{}` is empty or has a dot, which separates groups from settings in migrations",
                    group.name
                ));
            }
            if self.groups[..index].iter().any(|other| other.name == group.name) {
                problems.push(format!(
                    "two groups use the name `{}`: give each group a name of its own",
                    group.name
                ));
            }
            match group.defaults() {
                Ok(defaults) => {
                    for name in group.encrypted {
                        if !defaults.contains_key(*name) {
                            problems.push(format!(
                                "the group `{}` encrypts `{name}`, which isn't one of its settings",
                                group.name
                            ));
                        }
                    }
                }
                Err(error) => problems.push(error.to_string()),
            }
        }

        if problems.is_empty() {
            Ok(())
        } else {
            Err(problems.join("; "))
        }
    }
}
