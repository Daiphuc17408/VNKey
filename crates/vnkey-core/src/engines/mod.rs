//! Concrete [`InputEngine`](crate::InputEngine) implementations.

pub mod custom;
pub mod english;
pub mod telex;
pub mod vietnamese;
pub mod viqr;
pub mod vni;

pub use custom::{CustomEngine, CustomRuleSet};
pub use english::EnglishEngine;
pub use telex::TelexEngine;
pub use viqr::ViqrEngine;
pub use vni::VniEngine;
