use std::io::ErrorKind;
use std::path::{Path, PathBuf};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{} is not an OverField game folder: {missing} is missing", path.display())]
    NotAClient { path: PathBuf, missing: String },
    #[error(transparent)]
    Unity(#[from] unity::Error),
    #[error("the game's config is not in data.unity3d")]
    ConfigNotFound,
    #[error("data.unity3d holds {0} game configs, not one")]
    ConfigAmbiguous(usize),
    #[error("the game's config does not read: {0}")]
    Config(String),
    #[error("the server addresses are {over} bytes too long for the game's config")]
    AddressesTooLong { over: usize },
    #[error("the written file does not read back as written: {0}")]
    Verify(String),
    #[error("global-metadata.dat: {0}")]
    Metadata(String),
    #[error("the login SDK's address is in global-metadata.dat {0} times, not once")]
    SdkUrlNotFound(usize),
    #[error("{0:?} is not an http or https address of this kind")]
    BadUrl(String),
    #[error("the SDK login is not a Windows program")]
    BadLoginExe,
    #[error("the game's product name in data.unity3d: {0}")]
    ProductName(String),
    #[error("the product name {name:?} needs {need} bytes; the game's has room for {room}")]
    ProductNameTooLong {
        name: String,
        need: usize,
        room: usize,
    },
    #[error("the content manifest: {0}")]
    Manifest(String),
    #[error("the bundle {name} is not as its manifest lists it: {detail}")]
    BundleMismatch { name: String, detail: String },
    #[error("the list of the game's files: {0}")]
    FileList(String),
    #[error("{0} did not come as the game's list has it")]
    FileMismatch(String),
    #[error("{} holds other files", .0.display())]
    FolderInUse(PathBuf),
}

impl Error {
    /// What the system does not let the player write to, if that is the problem: a protected
    /// folder such as Program Files, or a disk that is only read.
    pub fn protected(&self) -> Option<&Path> {
        match self {
            Error::Io { path, source } => matches!(
                source.kind(),
                ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem
            )
            .then_some(path),
            _ => None,
        }
    }
}

pub(crate) fn io(path: impl Into<PathBuf>) -> impl FnOnce(std::io::Error) -> Error {
    let path = path.into();
    move |source| Error::Io { path, source }
}
