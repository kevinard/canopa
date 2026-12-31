//! The `canopa-v5` contract between Canopa Shell and external modules.
//! Wire models have no toolkit or application dependency. Tokio I/O is opt-in.

mod content;
mod error;
mod form;
mod lines;
pub mod v5;

pub use content::*;
pub use error::ProtocolError;
pub use form::*;
