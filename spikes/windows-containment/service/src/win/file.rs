//! Files in folders that the job can write to.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::Path;

use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
    FILE_SHARE_WRITE,
};

use super::handle;

fn refuse(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

/// Opens a regular file for reading and decides on the open handles, not on the path, so that
/// nothing can be swapped in between a check and the use.
///
/// The file's folder must be a real folder, not a reparse point. The file must be a regular file
/// with one name (a hard link could name a file that only the service may read), and it must lie
/// in the folder that was checked.
pub fn open_untrusted(path: &Path) -> io::Result<File> {
    let parent = path.parent().ok_or_else(|| refuse("no parent folder"))?;
    // Listing access, so that the missing delete sharing holds: the folder cannot be renamed or
    // deleted while this handle is open.
    let folder = OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(parent)?;
    let attributes = handle::information(&folder)?.attributes;
    if attributes & FILE_ATTRIBUTE_DIRECTORY == 0 || attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
    {
        return Err(refuse("the folder is not a real folder"));
    }
    // The default share mode allows read, write and delete: the game holds its log open.
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let information = handle::information(&file)?;
    if information.attributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
        return Err(refuse("not a regular file"));
    }
    if information.links != 1 {
        return Err(refuse("the file has more than one name"));
    }
    // An empty folder can be turned into a junction while it is open. Then the file is elsewhere.
    let file_path = handle::final_path(&file)?;
    let folder_of_file = file_path
        .iter()
        .rposition(|&unit| unit == u16::from(b'\\'))
        .map(|end| &file_path[..end]);
    if folder_of_file != Some(handle::final_path(&folder)?.as_slice()) {
        return Err(refuse("the file is outside its folder"));
    }
    Ok(file)
}

/// Clears the read-only attribute on every file under `root`, without following reparse points.
/// What cannot be changed is left for the delete to report.
///
/// Only for folders that the job cannot write to: this walks by path.
// The lint is about Unix, where this would make a file writable for everyone. This is Windows
// only, where it clears one attribute.
#[allow(clippy::permissions_set_readonly_false)]
pub fn clear_readonly(root: &Path) {
    let mut left = vec![root.to_owned()];
    while let Some(path) = left.pop() {
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            continue;
        }
        if metadata.is_dir() {
            if let Ok(entries) = fs::read_dir(&path) {
                left.extend(entries.filter_map(Result::ok).map(|entry| entry.path()));
            }
        } else {
            let mut permissions = metadata.permissions();
            if permissions.readonly() {
                permissions.set_readonly(false);
                let _ = fs::set_permissions(&path, permissions);
            }
        }
    }
}
