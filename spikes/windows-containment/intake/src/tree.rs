//! Reads the commit's tree and writes it out. The whole tree is checked before the first file
//! is written. Only new files and directories are created.

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use gix_hash::{Kind as HashKind, ObjectId};
use gix_object::{CommitRefIter, Kind, TreeRefIter};
use gix_pack::Bundle;
use proto::CommitId;

use crate::{Checkout, IntakeError, Limits, names};

struct Objects {
    bundle: Bundle,
    inflate: gix_zlib::Inflate,
}

impl Objects {
    /// Reads one object and hashes it again, so what is used is what the id names.
    fn read(&mut self, id: &ObjectId) -> Result<Option<(Kind, Vec<u8>)>, IntakeError> {
        let mut buffer = Vec::new();
        let found = self
            .bundle
            .find(
                id,
                &mut buffer,
                &mut self.inflate,
                &mut gix_pack::cache::Never,
            )
            .map_err(IntakeError::from_pack)?
            .map(|(object, _)| object.kind);
        let Some(kind) = found else {
            return Ok(None);
        };
        let actual = gix_object::compute_hash(HashKind::Sha1, kind, &buffer)
            .map_err(IntakeError::from_pack)?;
        if actual != *id {
            return Err(IntakeError::HashMismatch);
        }
        Ok(Some((kind, buffer)))
    }

    /// Reads an object that the commit refers to.
    fn expect(&mut self, id: &ObjectId, kind: Kind) -> Result<Vec<u8>, IntakeError> {
        match self.read(id)? {
            Some((found, data)) if found == kind => Ok(data),
            Some(_) => Err(IntakeError::MalformedObject),
            None => Err(IntakeError::ObjectMissing),
        }
    }
}

enum Entry {
    Directory(PathBuf),
    File(PathBuf, ObjectId),
}

pub(crate) fn checkout(
    bundle: Option<Bundle>,
    commit: &CommitId,
    target: &Path,
    limits: &Limits,
) -> Result<Checkout, IntakeError> {
    let mut objects = Objects {
        bundle: bundle.ok_or(IntakeError::CommitNotFound)?,
        inflate: gix_zlib::Inflate::default(),
    };
    let id =
        ObjectId::from_hex(commit.as_str().as_bytes()).map_err(|_| IntakeError::CommitNotFound)?;
    let (kind, data) = objects.read(&id)?.ok_or(IntakeError::CommitNotFound)?;
    if kind != Kind::Commit {
        return Err(IntakeError::NotACommit);
    }
    let root = CommitRefIter::from_bytes(&data, HashKind::Sha1)
        .tree_id()
        .map_err(|_| IntakeError::MalformedObject)?;

    let entries = plan(&mut objects, root, limits)?;

    let mut files = 0;
    let mut bytes: u64 = 0;
    for entry in entries {
        match entry {
            Entry::Directory(path) => fs::create_dir(target.join(path))?,
            Entry::File(path, blob) => {
                let content = objects.expect(&blob, Kind::Blob)?;
                bytes = bytes.saturating_add(content.len() as u64);
                if bytes > limits.max_unpacked_bytes {
                    return Err(IntakeError::UnpackedTooLarge);
                }
                OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(target.join(path))?
                    .write_all(&content)?;
                files += 1;
            }
        }
    }
    Ok(Checkout {
        commit: commit.clone(),
        files,
        bytes,
    })
}

/// Lists what to create, every directory before its content.
fn plan(objects: &mut Objects, root: ObjectId, limits: &Limits) -> Result<Vec<Entry>, IntakeError> {
    let mut entries = Vec::new();
    let mut trees = vec![(PathBuf::new(), root, 0)];
    while let Some((directory, id, depth)) = trees.pop() {
        let data = objects.expect(&id, Kind::Tree)?;
        let mut taken = HashSet::new();
        for entry in TreeRefIter::from_bytes(&data, HashKind::Sha1) {
            let entry = entry.map_err(|_| IntakeError::MalformedObject)?;
            if entries.len() as u64 >= limits.max_entries {
                return Err(IntakeError::TooManyEntries);
            }
            let name = names::check(entry.filename)?;
            if !taken.insert(name.to_uppercase()) {
                return Err(IntakeError::CaseCollision);
            }
            let path = directory.join(name);
            if entry.mode.is_tree() {
                if depth == limits.max_depth {
                    return Err(IntakeError::TooDeep);
                }
                entries.push(Entry::Directory(path.clone()));
                trees.push((path, entry.oid.to_owned(), depth + 1));
            } else if entry.mode.is_blob() {
                entries.push(Entry::File(path, entry.oid.to_owned()));
            } else if entry.mode.is_link() {
                return Err(IntakeError::Symlink);
            } else {
                return Err(IntakeError::Submodule);
            }
        }
    }
    Ok(entries)
}
