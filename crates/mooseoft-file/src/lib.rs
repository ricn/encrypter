//! Signed file and collection packages.
mod collection;
mod envelope;
pub use envelope::*;
mod package;
mod selection;
pub use collection::{CollectionEntry, CollectionIndex};
pub use package::*;
pub use selection::Collection;
