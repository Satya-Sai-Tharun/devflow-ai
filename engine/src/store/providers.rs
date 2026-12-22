//! Model providers. API keys are never here: they live in the keychain.

use sqlx::Row;
use sqlx::sqlite::SqliteRow;
use url::{Host, Url};

use super::{Store, new_id, now_ms};
use crate::error::{Error, ErrorCode};
use crate::secrets::KeyStore;

words!(ProviderKind {
    Anthropic = "anthropic",
    OpenAiCompatible = "openai_compatible",
});

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    /// Empty for a provider that is not saved yet.
    pub id: String,
    pub kind: ProviderKind,
    pub name: String,
    pub base_url: String,
    pub needs_key: bool,
    pub default_model: Option<String>,
    pub last_checked_at: Option<i64>,
    pub last_check_error: Option<String>,
    /// Set by the store.
    pub created_at: i64,
}

/// An address a key may be sent to: `https`, or `http` to this computer (S8).
pub fn check_base_url(url: &str) -> Result<Url, Error> {
    let refused = |why: &str| invalid("base_url", why);
    let url = Url::parse(url).map_err(|_| refused("The address is not a URL."))?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(refused(
            "The address must not contain a user name or password.",
        ));
    }
    // Either could carry a key, which would be saved in the database (S7).
    if url.query().is_some() || url.fragment().is_some() {
        return Err(refused("The address must not contain ? or #."));
    }
    let local = match url.host() {
        Some(Host::Domain(name)) => name == "localhost",
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    };
    match url.scheme() {
        "https" => Ok(url),
        "http" if local => Ok(url),
        _ => Err(refused(
            "The address must start with https. Plain http is only for this computer.",
        )),
    }
}

impl Store {
    /// Adds the provider when its `id` is empty, and otherwise replaces it.
    /// A new scheme, host or port removes the stored key (S8).
    pub async fn save_provider(
        &self,
        mut provider: Provider,
        keys: &dyn KeyStore,
    ) -> Result<Provider, Error> {
        bounded("name", &provider.name, 100)?;
        let url = check_base_url(&provider.base_url)?;
        provider.base_url = url.as_str().into();
        let new = provider.id.is_empty();
        let sql = if new {
            provider.id = new_id();
            provider.created_at = now_ms();
            "INSERT INTO providers (kind, name, base_url, needs_key, default_model,
                 last_checked_at, last_check_error, created_at, id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) RETURNING created_at"
        } else {
            // Before the row changes: a failure must never leave the key with a new address.
            let old = self.provider(&provider.id).await?;
            if Url::parse(&old.base_url).map_or(true, |was| was.origin() != url.origin()) {
                remove_key(&old, keys)?;
            }
            "UPDATE providers SET kind = ?1, name = ?2, base_url = ?3, needs_key = ?4,
                 default_model = ?5, last_checked_at = ?6, last_check_error = ?7
             WHERE id = ?9 RETURNING created_at"
        };
        let row = sqlx::query(sql)
            .bind(provider.kind.as_str())
            .bind(&provider.name)
            .bind(&provider.base_url)
            .bind(provider.needs_key)
            .bind(&provider.default_model)
            .bind(provider.last_checked_at)
            .bind(&provider.last_check_error)
            .bind(provider.created_at)
            .bind(&provider.id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| match error.as_database_error() {
                Some(db) if db.is_unique_violation() => {
                    conflict("A provider with this name already exists.")
                }
                _ => failed(error),
            })?
            .ok_or_else(|| not_found("provider"))?;
        provider.created_at = row.try_get(0).map_err(failed)?;
        Ok(provider)
    }

    /// All providers, by name.
    pub async fn providers(&self) -> Result<Vec<Provider>, Error> {
        sqlx::query("SELECT * FROM providers ORDER BY name")
            .fetch_all(&self.pool)
            .await
            .map_err(failed)?
            .iter()
            .map(from_row)
            .collect()
    }

    pub async fn provider(&self, id: &str) -> Result<Provider, Error> {
        let row = sqlx::query("SELECT * FROM providers WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(failed)?
            .ok_or_else(|| not_found("provider"))?;
        from_row(&row)
    }

    /// Projects and tasks that used it keep their rows, without a provider.
    /// Its key is removed first, so none is left without a provider.
    pub async fn delete_provider(&self, id: &str, keys: &dyn KeyStore) -> Result<(), Error> {
        remove_key(&self.provider(id).await?, keys)?;
        let done = sqlx::query("DELETE FROM providers WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(failed)?;
        if done.rows_affected() == 0 {
            return Err(not_found("provider"));
        }
        Ok(())
    }
}

/// A provider that needs no key must still work where there is no keychain.
fn remove_key(provider: &Provider, keys: &dyn KeyStore) -> Result<(), Error> {
    match keys.delete(&provider.id) {
        Err(error) if provider.needs_key => Err(error),
        _ => Ok(()),
    }
}

fn from_row(row: &SqliteRow) -> Result<Provider, Error> {
    let kind: String = row.try_get("kind").map_err(failed)?;
    Ok(Provider {
        id: row.try_get("id").map_err(failed)?,
        kind: ProviderKind::parse(&kind)
            .ok_or_else(|| Error::internal("A stored provider has an unknown kind."))?,
        name: row.try_get("name").map_err(failed)?,
        base_url: row.try_get("base_url").map_err(failed)?,
        needs_key: row.try_get("needs_key").map_err(failed)?,
        default_model: row.try_get("default_model").map_err(failed)?,
        last_checked_at: row.try_get("last_checked_at").map_err(failed)?,
        last_check_error: row.try_get("last_check_error").map_err(failed)?,
        created_at: row.try_get("created_at").map_err(failed)?,
    })
}

// Shared with `projects` and `settings`.

pub(super) fn failed(_: sqlx::Error) -> Error {
    Error::internal("The database could not be read or written.")
}

pub(super) fn invalid(field: &str, message: &str) -> Error {
    Error {
        code: ErrorCode::InvalidInput,
        message: message.into(),
        detail: Some(field.into()),
    }
}

pub(super) fn not_found(what: &str) -> Error {
    Error {
        code: ErrorCode::NotFound,
        message: format!("That {what} does not exist."),
        detail: None,
    }
}

pub(super) fn conflict(message: &str) -> Error {
    Error {
        code: ErrorCode::Conflict,
        message: message.into(),
        detail: None,
    }
}

/// 1 to `most` characters. A NUL would end the text early for SQLite's `length`.
pub(super) fn bounded(field: &str, text: &str, most: usize) -> Result<(), Error> {
    if text.is_empty() || text.contains('\0') || text.chars().count() > most {
        let message = format!("The {field} must have 1 to {most} characters.");
        return Err(invalid(field, &message));
    }
    Ok(())
}
