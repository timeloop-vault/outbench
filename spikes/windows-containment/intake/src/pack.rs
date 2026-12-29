//! The pack: a size check of every object before anything is resolved, then indexing with
//! `gix-pack`.

use std::io::BufRead;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use gix_hash::Kind;
use gix_pack::Bundle;
use gix_pack::bundle::write::Options;
use gix_pack::data::input::{BytesToEntriesIter, EntryDataMode, Mode};
use gix_utils::progress::Discard;

use crate::{IntakeError, Limits};

/// Walks the pack stream once. The indexer limits single buffers only, and it can keep every
/// base of a deep delta tree in memory at once, so the sum has to be bounded here.
///
/// `length` is the number of bytes from the start of the pack to the end of the file.
pub(crate) fn check(
    pack: &mut impl BufRead,
    length: u64,
    limits: &Limits,
) -> Result<(), IntakeError> {
    let entries =
        BytesToEntriesIter::new_from_header(pack, Mode::Verify, EntryDataMode::Keep, Kind::Sha1)
            .map_err(IntakeError::from_pack)?;
    if entries.len() > usize::try_from(limits.max_objects).unwrap_or(usize::MAX) {
        return Err(IntakeError::TooManyObjects);
    }

    let mut inflate = gix_zlib::Inflate::default();
    let mut total: u64 = 0;
    // The pack header, and an empty pack still has its trailing hash.
    let mut end: u64 = 12;
    for entry in entries {
        let entry = entry.map_err(IntakeError::from_pack)?;
        end = entry.pack_offset + u64::from(entry.header_size) + entry.compressed_size;
        let size = if entry.header.is_delta() {
            if entry.decompressed_size > limits.max_object_bytes {
                return Err(IntakeError::ObjectTooLarge);
            }
            // A delta starts with the base size and the result size, at most 10 bytes each.
            let mut start = [0; 20];
            inflate.reset();
            let compressed = entry.compressed.as_deref().unwrap_or_default();
            let (_, _, produced) = inflate
                .prefix(compressed, &mut start)
                .map_err(IntakeError::from_pack)?;
            delta_result_size(&start[..produced]).ok_or(IntakeError::MalformedObject)?
        } else {
            entry.decompressed_size
        };
        if size > limits.max_object_bytes {
            return Err(IntakeError::ObjectTooLarge);
        }
        total = total.saturating_add(size);
        if total > limits.max_unpacked_bytes {
            return Err(IntakeError::UnpackedTooLarge);
        }
    }
    // 20 bytes of SHA-1 follow the last entry. Anything else is not part of the bundle format.
    if length > end + 20 {
        return Err(IntakeError::TrailingData);
    }
    Ok(())
}

/// The second of the two little-endian base-128 numbers at the start of a delta.
fn delta_result_size(delta: &[u8]) -> Option<u64> {
    let mut bytes = delta.iter();
    let mut number = || {
        let mut value = 0u64;
        for shift in (0..u64::BITS).step_by(7) {
            let byte = *bytes.next()?;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    };
    number()?;
    number()
}

/// Writes pack and index into `directory`. Object ids in the index are hashed from the content
/// here. Returns `None` for a pack without objects.
pub(crate) fn index(
    pack: &mut dyn BufRead,
    directory: &Path,
    limits: &Limits,
) -> Result<Option<Bundle>, IntakeError> {
    let buffer_limit = usize::try_from(limits.max_object_bytes).unwrap_or(usize::MAX);
    let written = Bundle::write_to_directory(
        pack,
        Some(directory),
        &mut Discard,
        &AtomicBool::new(false),
        None::<gix_object::find::Never>,
        Kind::Sha1,
        Options {
            thread_limit: Some(1),
            iteration_mode: Mode::Verify,
            alloc_limit_bytes: Some(buffer_limit),
            ..Options::default()
        },
    )
    .map_err(IntakeError::from_pack)?;
    let Some(index_path) = written.index_path else {
        return Ok(None);
    };
    let mut bundle = Bundle::at(index_path, Kind::Sha1).map_err(IntakeError::from_pack)?;
    bundle.pack = bundle.pack.with_alloc_limit_bytes(Some(buffer_limit));
    Ok(Some(bundle))
}
