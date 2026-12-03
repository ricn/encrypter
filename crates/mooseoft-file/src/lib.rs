//! Streaming age I/O and signed file and collection packages.
mod age_io;
mod collection;
mod envelope;
pub use envelope::*;
mod package;
mod selection;
pub use age_io::*;
pub use collection::{CollectionEntry, CollectionIndex};
pub use package::*;
pub use selection::Collection;
