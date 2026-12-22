//! The DevFlow engine: the business rules shared by the desktop app and the CLI.

/// An enum whose values are stored and sent as fixed words.
macro_rules! words {
    ($name:ident { $($variant:ident = $word:literal),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
        pub enum $name {
            $(#[serde(rename = $word)] $variant),+
        }

        impl $name {
            pub const ALL: &[Self] = &[$(Self::$variant),+];

            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $word),+
                }
            }

            pub fn parse(text: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|value| value.as_str() == text)
            }
        }
    };
}

mod agent;
pub mod app;
mod checks;
mod compact;
mod decide;
mod diagnostics;
mod die;
pub mod error;
pub mod limits;
pub mod logging;
pub mod paths;
pub mod permission;
pub mod provider;
pub mod repo;
mod runner;
pub mod secrets;
pub mod store;
pub mod system;
pub mod task;
pub mod tools;
pub mod wire;

pub use runner::{Continue, Decision, Engine, EngineOptions, ProviderSource, Scope};

/// What the tests need to stand in for the agent.
#[cfg(feature = "fake-provider")]
pub mod testing {
    pub use crate::runner::{Claim, Ending, Timing, Work, engine};
}
