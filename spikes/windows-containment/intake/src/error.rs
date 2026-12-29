/// Why a bundle was refused. Untrusted text is left out of the messages.
#[derive(Debug, thiserror::Error)]
pub enum IntakeError {
    #[error("the work directory is not empty")]
    WorkNotEmpty,
    #[error("the bundle file is larger than allowed")]
    BundleTooLarge,
    #[error("not a git bundle")]
    NotABundle,
    #[error("only version 2 bundles are accepted")]
    UnsupportedVersion,
    #[error("the bundle header has a capability line")]
    Capability,
    #[error("the bundle needs a prerequisite commit")]
    Prerequisite,
    #[error("the bundle header is malformed")]
    MalformedHeader,
    #[error("the bundle header is longer than allowed")]
    HeaderTooLarge,
    #[error("the bundle lists more refs than allowed")]
    TooManyRefs,
    #[error("the pack has more objects than allowed")]
    TooManyObjects,
    #[error("an object is larger than allowed")]
    ObjectTooLarge,
    #[error("the unpacked content is larger than allowed")]
    UnpackedTooLarge,
    #[error("the pack needs a delta base that is not in it")]
    ThinPack,
    #[error("the pack is followed by further data")]
    TrailingData,
    #[error("the pack needs more memory than allowed")]
    PackAllocation,
    #[error("the pack is damaged")]
    Pack(#[source] gix_error::Error),
    #[error("the commit is not in the bundle")]
    CommitNotFound,
    #[error("the id does not name a commit")]
    NotACommit,
    #[error("the commit needs a tree or file that is not in the bundle")]
    ObjectMissing,
    #[error("an object does not hash to its id")]
    HashMismatch,
    #[error("a commit or tree object is malformed")]
    MalformedObject,
    #[error("the tree has a symlink")]
    Symlink,
    #[error("the tree has a submodule or another special entry")]
    Submodule,
    #[error("the tree has an entry named '.git'")]
    DotGit,
    #[error("the tree has an entry with an empty name")]
    EmptyName,
    #[error("the tree has an entry named '.' or '..'")]
    DotName,
    #[error("the tree has an entry name with a character that is not allowed")]
    BadCharacter,
    #[error("the tree has an entry name that ends with a dot or a space")]
    TrailingDotOrSpace,
    #[error("the tree has an entry with a reserved Windows device name")]
    ReservedName,
    #[error("the tree has an entry name that is not UTF-8")]
    NotUtf8,
    #[error("the tree has two entries that differ only by case")]
    CaseCollision,
    #[error("the tree has more files and directories than allowed")]
    TooManyEntries,
    #[error("the tree is nested deeper than allowed")]
    TooDeep,
    #[error("a file operation failed")]
    Io(#[from] std::io::Error),
}

impl IntakeError {
    pub(crate) fn from_pack(error: gix_error::Error) -> Self {
        if error.is_resource_exhausted() {
            Self::PackAllocation
        } else if error.is_not_found() {
            Self::ThinPack
        } else {
            Self::Pack(error)
        }
    }
}
