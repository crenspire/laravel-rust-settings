//! Who a group's settings belong to.

use std::fmt;

use laravel::db::Value;
use laravel::model::Model;
use laravel::str::Uuid;

use crate::config::KeyType;
use crate::error::SettingsError;

/// Who a group's settings belong to: the application as a whole ([`Scope::global`]), or one
/// model, such as a user or a tenant ([`Scope::of`]).
///
/// ```ignore
/// let prefs = Preferences::load_for(&Scope::of(&user)).await?;
/// ```
///
/// Scoped rows store the model's morph name in `settable_type` and its key in `settable_id`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Scope {
    owner: Option<Owner>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Owner {
    morph: String,
    key: String,
}

impl Scope {
    /// The application's own settings, which belong to no model.
    #[must_use]
    pub const fn global() -> Self {
        Self { owner: None }
    }

    /// The settings of `model`: its morph name and its key.
    #[must_use]
    pub fn of<M: Model>(model: &M) -> Self {
        Self::new(M::META.morph, M::META.key.get(model))
    }

    /// The settings of the model with the morph name `morph` and the key `key`, for when you
    /// have a model's key but not the model.
    #[must_use]
    pub fn new(morph: impl Into<String>, key: impl fmt::Display) -> Self {
        Self {
            owner: Some(Owner {
                morph: morph.into(),
                key: key.to_string(),
            }),
        }
    }

    /// Whether this is the application's global scope.
    #[must_use]
    pub const fn is_global(&self) -> bool {
        self.owner.is_none()
    }

    /// The model's morph name, or `None` for the global scope.
    #[must_use]
    pub fn morph(&self) -> Option<&str> {
        self.owner.as_ref().map(|owner| owner.morph.as_str())
    }

    /// The model's key as text, or `None` for the global scope.
    #[must_use]
    pub fn key(&self) -> Option<&str> {
        self.owner.as_ref().map(|owner| owner.key.as_str())
    }

    /// The `settable_id` value of this scope, bound as `key_type`.
    pub(crate) fn key_value(&self, key_type: KeyType) -> Result<Value<'static>, SettingsError> {
        let Some(owner) = &self.owner else {
            return Ok(null_key(key_type));
        };
        let invalid = || SettingsError::InvalidKey {
            key: owner.key.clone(),
            key_type,
        };

        Ok(match key_type {
            KeyType::Int => Value::BigInteger(Some(owner.key.parse::<i64>().map_err(|_| invalid())?)),
            KeyType::Uuid => Value::Uuid(Some(Uuid::parse_str(&owner.key).map_err(|_| invalid())?)),
            KeyType::String => Value::Text(Some(owner.key.clone().into())),
        })
    }
}

/// A NULL `settable_id`, typed as the column.
pub(crate) fn null_key(key_type: KeyType) -> Value<'static> {
    match key_type {
        KeyType::Int => Value::BigInteger(None),
        KeyType::Uuid => Value::Uuid(None),
        KeyType::String => Value::Text(None),
    }
}

impl fmt::Display for Scope {
    /// `global`, or the model's morph name and key, such as `user:42`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.owner {
            None => f.write_str("global"),
            Some(owner) => write!(f, "{}:{}", owner.morph, owner.key),
        }
    }
}
