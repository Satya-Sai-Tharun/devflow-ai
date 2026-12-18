//! Process configuration. Error messages name variables and never include values.
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Environment {
    Local,
    Ci,
    Production,
}

// No `Debug`: `database_url` carries a password.
pub struct Settings {
    pub environment: Environment,
    pub log_level: tracing::Level,
    pub json_logs: bool,
    pub api_host: String,
    pub api_port: u16,
    pub database_url: String,
}

#[derive(Debug)]
pub struct SettingsError(String);

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Invalid configuration: {}", self.0)
    }
}

impl std::error::Error for SettingsError {}

impl Settings {
    /// Reads the process environment, filled from the nearest `.env` in this or a
    /// parent directory. Real environment variables win over the file.
    pub fn load() -> Result<Self, SettingsError> {
        match dotenvy::dotenv() {
            Err(error) if !error.not_found() => {
                return Err(SettingsError(".env: could not be read or parsed".into()));
            }
            _ => {}
        }
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, SettingsError> {
        let fail = |name: &str, reason: &str| SettingsError(format!("{name}: {reason}"));
        let get = |name: &str, default: &str| lookup(name).unwrap_or_else(|| default.into());

        let environment = match get("DEVFLOW_ENV", "local").as_str() {
            "local" => Environment::Local,
            "ci" => Environment::Ci,
            "production" => Environment::Production,
            _ => return Err(fail("DEVFLOW_ENV", "must be local, ci or production")),
        };
        let log_level = match get("DEVFLOW_LOG_LEVEL", "INFO").as_str() {
            "DEBUG" => tracing::Level::DEBUG,
            "INFO" => tracing::Level::INFO,
            "WARNING" => tracing::Level::WARN,
            "ERROR" | "CRITICAL" => tracing::Level::ERROR,
            _ => return Err(fail("DEVFLOW_LOG_LEVEL", "unknown level")),
        };
        let json_logs = match get("DEVFLOW_LOG_FORMAT", "text").as_str() {
            "json" => true,
            "text" => false,
            _ => return Err(fail("DEVFLOW_LOG_FORMAT", "must be text or json")),
        };
        if environment == Environment::Production && !json_logs {
            return Err(fail("DEVFLOW_LOG_FORMAT", "must be json in production"));
        }
        let api_port = match get("DEVFLOW_API_PORT", "8000").parse() {
            Ok(port) if port > 0 => port,
            _ => return Err(fail("DEVFLOW_API_PORT", "must be between 1 and 65535")),
        };
        let database_url = lookup("DEVFLOW_DATABASE_URL")
            .ok_or_else(|| fail("DEVFLOW_DATABASE_URL", "is required"))?;
        let is_postgres = ["postgres://", "postgresql://"]
            .iter()
            .any(|scheme| database_url.starts_with(scheme));
        if !is_postgres
            || database_url
                .parse::<sqlx::postgres::PgConnectOptions>()
                .is_err()
        {
            return Err(fail("DEVFLOW_DATABASE_URL", "must be a postgres:// URL"));
        }

        Ok(Self {
            environment,
            log_level,
            json_logs,
            api_host: get("DEVFLOW_API_HOST", "127.0.0.1"),
            api_port,
            database_url,
        })
    }
}
