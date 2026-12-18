//! Unity file formats the launcher needs: UnityFS bundles (reading them, and patching bytes
//! in place) and the object table of a serialized file.

mod bundle;
mod error;
mod read;
mod serialized;

pub use bundle::{BlockInfo, Bundle, Compression, Node};
pub use error::{Error, Format, Result};
pub use serialized::{ObjectInfo, SerializedFile};

#[cfg(feature = "testing")]
pub mod testing;
