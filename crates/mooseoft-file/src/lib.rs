//! Signed file and collection packages.
mod collection;
mod envelope;
pub use envelope::*;
#[cfg(feature = "guest-candidate")]
pub mod guest;
mod package;
mod selection;
pub use collection::{CollectionEntry, CollectionIndex};
pub use package::*;
pub use selection::Collection;
