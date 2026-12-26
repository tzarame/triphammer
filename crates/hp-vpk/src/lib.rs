mod archive;
mod error;
/// The index of the paths of an archive, shared with `hp-gma`.
#[doc(hidden)]
pub mod index;
mod tree;

pub use archive::{Entries, VpkArchive, VpkEntry};
pub use error::VpkError;
pub use index::{Paths, normalize_path};
