//! Turns an untrusted git bundle into a fresh checkout of one named commit, without a Git
//! installation. Nothing from the bundle is executed: no hooks, filters, attributes or config.

mod error;
mod header;
mod names;
mod pack;
mod tree;

use std::fs::{self, File};
use std::io::{self, BufReader};
use std::path::Path;

use proto::CommitId;

pub use error::IntakeError;

/// What intake accepts at most.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Size of the bundle file.
    pub max_bundle_bytes: u64,
    /// Bytes before the pack.
    pub max_header_bytes: u64,
    /// Ref lines in the header.
    pub max_refs: u32,
    /// Objects in the pack.
    pub max_objects: u32,
    /// Size of one object, and of one buffer the pack reader allocates.
    pub max_object_bytes: u64,
    /// Sum of all objects in the pack once unpacked, and separately of all checked-out files.
    pub max_unpacked_bytes: u64,
    /// Files and directories in the checkout.
    pub max_entries: u64,
    /// Nesting of directories in the checkout.
    pub max_depth: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_bundle_bytes: 64 << 20,
            max_header_bytes: 64 << 10,
            max_refs: 1_000,
            max_objects: 100_000,
            max_object_bytes: 64 << 20,
            max_unpacked_bytes: 512 << 20,
            max_entries: 10_000,
            max_depth: 32,
        }
    }
}

/// A finished checkout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkout {
    /// The commit that was checked out. Its content hashes to this id.
    pub commit: CommitId,
    pub files: u64,
    /// Sum of the file sizes.
    pub bytes: u64,
}

/// Unpacks `bundle` into `work/repo` and writes the tree of `commit` to `work/checkout`.
///
/// `work` must be an empty directory that only the caller can write to, and `work/repo` must
/// never be shown to the job. After an error, `work` holds partial content: delete it.
///
/// # Errors
///
/// When the bundle is refused (one [`IntakeError`] variant per reason) or a file operation
/// fails.
pub fn checkout_bundle(
    bundle: &Path,
    commit: &CommitId,
    work: &Path,
    limits: &Limits,
) -> Result<Checkout, IntakeError> {
    if fs::read_dir(work)?.next().is_some() {
        return Err(IntakeError::WorkNotEmpty);
    }

    let file = File::open(bundle)?;
    let size = file.metadata()?.len();
    if size > limits.max_bundle_bytes {
        return Err(IntakeError::BundleTooLarge);
    }
    let mut reader = BufReader::new(file);
    header::read(&mut reader, limits)?;
    let pack_start = io::Seek::stream_position(&mut reader)?;
    pack::check(&mut reader, size - pack_start.min(size), limits)?;
    io::Seek::seek(&mut reader, io::SeekFrom::Start(pack_start))?;

    let repo = work.join("repo");
    let pack_dir = repo.join("objects").join("pack");
    for dir in [&repo, &repo.join("objects"), &pack_dir] {
        fs::create_dir(dir)?;
    }
    let objects = pack::index(&mut reader, &pack_dir, limits)?;

    let checkout = work.join("checkout");
    fs::create_dir(&checkout)?;
    tree::checkout(objects, commit, &checkout, limits)
}
