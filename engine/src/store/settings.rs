//! App preferences: one row for each, holding a JSON value.

use sqlx::Row;

use super::Store;
use super::providers::{failed, invalid};
use crate::error::Error;

words!(Theme {
    System = "system",
    Light = "light",
    Dark = "dark",
});

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS, serde::Deserialize)]
pub struct Settings {
    pub token_limit: i64,
    /// `None` for no cost limit.
    pub cost_limit_microusd: Option<i64>,
    pub max_running: u32,
    pub theme: Theme,
    pub check_for_updates: bool,
    pub command_notice_seen: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            token_limit: 2_000_000,
            cost_limit_microusd: Some(2_000_000),
            max_running: 2,
            theme: Theme::System,
            check_for_updates: false,
            command_notice_seen: false,
        }
    }
}

impl Store {
    /// The defaults, replaced by what is stored. Unknown and unreadable values are left alone.
    pub async fn settings(&self) -> Result<Settings, Error> {
        let rows = sqlx::query("SELECT key, value FROM settings")
            .fetch_all(&self.pool)
            .await
            .map_err(failed)?;
        let mut settings = Settings::default();
        for row in rows {
            let key: String = row.try_get("key").map_err(failed)?;
            let value: String = row.try_get("value").map_err(failed)?;
            let value = value.as_str();
            match key.as_str() {
                "token_limit" => {
                    if let Some(n) = value.parse().ok().filter(|n| *n > 0) {
                        settings.token_limit = n;
                    }
                }
                "cost_limit_microusd" if value == "null" => settings.cost_limit_microusd = None,
                "cost_limit_microusd" => {
                    if let Some(n) = value.parse().ok().filter(|n| *n > 0) {
                        settings.cost_limit_microusd = Some(n);
                    }
                }
                "max_running" => {
                    if let Some(n) = value.parse().ok().filter(|n| *n > 0) {
                        settings.max_running = n;
                    }
                }
                "theme" => {
                    let word = value.strip_prefix('"').and_then(|v| v.strip_suffix('"'));
                    if let Some(theme) = word.and_then(Theme::parse) {
                        settings.theme = theme;
                    }
                }
                "check_for_updates" => {
                    settings.check_for_updates =
                        value.parse().unwrap_or(settings.check_for_updates);
                }
                "command_notice_seen" => {
                    settings.command_notice_seen =
                        value.parse().unwrap_or(settings.command_notice_seen);
                }
                _ => {}
            }
        }
        Ok(settings)
    }

    /// Writes all known settings. Rows with other keys stay.
    pub async fn save_settings(&self, settings: &Settings) -> Result<(), Error> {
        for (field, wrong) in [
            ("token_limit", settings.token_limit <= 0),
            (
                "cost_limit_microusd",
                settings.cost_limit_microusd.is_some_and(|n| n <= 0),
            ),
            ("max_running", settings.max_running == 0),
        ] {
            if wrong {
                return Err(invalid(field, "A limit must be above zero."));
            }
        }
        let cost = settings.cost_limit_microusd;
        let values = [
            ("token_limit", settings.token_limit.to_string()),
            (
                "cost_limit_microusd",
                cost.map_or("null".into(), |n| n.to_string()),
            ),
            ("max_running", settings.max_running.to_string()),
            ("theme", format!("\"{}\"", settings.theme.as_str())),
            ("check_for_updates", settings.check_for_updates.to_string()),
            (
                "command_notice_seen",
                settings.command_notice_seen.to_string(),
            ),
        ];
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(failed)?;
        for (key, value) in values {
            sqlx::query(
                "INSERT INTO settings (key, value) VALUES (?, ?)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            )
            .bind(key)
            .bind(value)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
        }
        tx.commit().await.map_err(failed)
    }
}
