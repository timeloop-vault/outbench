//! The portable parts of a screenshot: its file name, pixel order, and writing and checking the
//! PNG.

use std::fs::File;
use std::io::{self, BufWriter, Read, Write};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use proto::JobId;

use crate::config::is_local_absolute;

/// The largest width or height that is captured or accepted.
pub const MAX_SIDE: u32 = 16_384;
/// The largest file that is accepted.
const MAX_FILE_LEN: u64 = 64 * 1024 * 1024;
/// The signature, then the length, type, width and height of the first chunk.
const HEADER_LEN: usize = 24;

/// The name of the `n`th screenshot, taken during job `job_id`.
#[must_use]
pub fn file_name(job_id: &JobId, n: u32) -> String {
    format!("{job_id}-{n}.png")
}

/// Whether the helper may write to `path`: absolute on a local drive, and named `.png`.
#[must_use]
pub fn is_output_path(path: &Path) -> bool {
    is_local_absolute(path)
        && path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png"))
}

/// Turns BGRA pixels into opaque RGBA in place. The alpha that GDI leaves means nothing.
pub fn bgra_to_rgba(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
}

/// Writes an 8-bit RGBA PNG to a file that must not exist. A partly written file is removed.
///
/// # Errors
///
/// When the file exists or cannot be written, or `rgba` does not fit the size.
pub fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<()> {
    let file = File::create_new(path).context("cannot create the file")?;
    // The file is closed when `encode` returns.
    let written = encode(file, width, height, rgba);
    if written.is_err() {
        // The write error is the one to report.
        let _ = std::fs::remove_file(path);
    }
    written
}

fn encode(file: File, width: u32, height: u32, rgba: &[u8]) -> Result<()> {
    let mut out = BufWriter::new(file);
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgba)?;
    writer.finish()?;
    out.flush()?;
    Ok(())
}

/// Width and height of the PNG at `path`, from its header.
///
/// # Errors
///
/// When the file cannot be read, is too large or does not start like a PNG of an accepted size.
pub fn size_of_file(path: &Path) -> Result<(u32, u32)> {
    let file = File::open(path).context("cannot open the screenshot")?;
    ensure!(
        file.metadata()?.len() <= MAX_FILE_LEN,
        "the screenshot file is too large"
    );
    size_of_png(file).context("the screenshot file is not a usable PNG")
}

fn size_of_png(mut reader: impl Read) -> io::Result<(u32, u32)> {
    let mut header = [0_u8; HEADER_LEN];
    reader.read_exact(&mut header)?;
    // Signature, a first chunk of 13 bytes, and its type.
    if header[..16] != *b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR" {
        return Err(io::Error::other("no PNG signature and IHDR"));
    }
    let number = |at: usize| {
        u32::from_be_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]])
    };
    let (width, height) = (number(16), number(20));
    let accepted = 1..=MAX_SIDE;
    if !accepted.contains(&width) || !accepted.contains(&height) {
        return Err(io::Error::other("size out of range"));
    }
    Ok((width, height))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A directory of one test, removed when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(test: &str) -> Self {
            let name = format!("ob-shot-{}-{test}", std::process::id());
            let path = std::env::temp_dir().join(name);
            // Left over from an earlier process with the same id, if anything.
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The start of a PNG: signature, length and type of the first chunk, width and height.
    fn header(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        bytes.extend(width.to_be_bytes());
        bytes.extend(height.to_be_bytes());
        bytes
    }

    #[test]
    fn file_names() {
        let id: JobId = "abcd1234".parse().unwrap();
        assert_eq!(file_name(&id, 0), "abcd1234-0.png");
        assert_eq!(file_name(&id, u32::MAX), "abcd1234-4294967295.png");
    }

    #[test]
    fn output_paths() {
        for path in [r"C:\shots\a.png", "d:/shots/a.PNG"] {
            assert!(is_output_path(Path::new(path)), "refused {path:?}");
        }
        for path in [
            "",
            "a.png",
            r"shots\a.png",
            r"\shots\a.png",
            "C:a.png",
            r"\\host\share\a.png",
            r"C:\shots\..\a.png",
            "C:/shots/../a.png",
            r"C:\shots\a",
            r"C:\shots\a.jpg",
            r"C:\shots\a.png.exe",
            r"C:\shots\a.png ",
            r"C:\shots\a.exe:b.png",
            "C:\\shots\\a\n.png",
        ] {
            assert!(!is_output_path(Path::new(path)), "accepted {path:?}");
        }
    }

    #[test]
    fn pixels_become_opaque_rgba() {
        let mut pixels = [1, 2, 3, 0, 10, 20, 30, 128];
        bgra_to_rgba(&mut pixels);
        assert_eq!(pixels, [3, 2, 1, 255, 30, 20, 10, 255]);
    }

    #[test]
    fn written_png_has_its_size_and_pixels() {
        let dir = TempDir::new("written");
        let path = dir.0.join("a.png");
        let rgba: Vec<u8> = (0..3 * 2 * 4).collect();
        write_png(&path, 3, 2, &rgba).unwrap();
        assert_eq!(size_of_file(&path).unwrap(), (3, 2));

        let file = io::BufReader::new(File::open(&path).unwrap());
        let mut reader = png::Decoder::new(file).read_info().unwrap();
        let mut decoded = vec![0; rgba.len()];
        reader.next_frame(&mut decoded).unwrap();
        assert_eq!(decoded, rgba);
    }

    #[test]
    fn an_existing_file_is_kept() {
        let dir = TempDir::new("existing");
        let path = dir.0.join("a.png");
        std::fs::write(&path, b"before").unwrap();
        assert!(write_png(&path, 1, 1, &[0; 4]).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"before");
    }

    #[test]
    fn a_failed_write_leaves_no_file() {
        let dir = TempDir::new("failed");
        let path = dir.0.join("a.png");
        assert!(write_png(&path, 2, 2, &[0; 4]).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn header_accepts_the_size_limits() {
        for (width, height) in [(1, 1), (MAX_SIDE, MAX_SIDE), (640, 480)] {
            let bytes = header(width, height);
            assert_eq!(size_of_png(bytes.as_slice()).unwrap(), (width, height));
        }
    }

    #[test]
    fn header_refuses() {
        let good = header(2, 2);
        let mut bad_signature = good.clone();
        bad_signature[1] = b'J';
        let mut bad_length = good.clone();
        bad_length[11] = 12;
        let mut not_ihdr = good.clone();
        not_ihdr[12..16].copy_from_slice(b"IDAT");
        for bytes in [
            Vec::new(),
            good[..8].to_vec(),
            good[..HEADER_LEN - 1].to_vec(),
            bad_signature,
            bad_length,
            not_ihdr,
            header(0, 1),
            header(1, 0),
            header(MAX_SIDE + 1, 1),
            header(1, MAX_SIDE + 1),
            header(u32::MAX, u32::MAX),
        ] {
            assert!(size_of_png(bytes.as_slice()).is_err(), "accepted {bytes:?}");
        }
    }

    #[test]
    fn file_length_is_capped() {
        let dir = TempDir::new("capped");
        let path = dir.0.join("a.png");
        std::fs::write(&path, header(2, 2)).unwrap();
        let file = File::options().write(true).open(&path).unwrap();
        file.set_len(MAX_FILE_LEN).unwrap();
        assert_eq!(size_of_file(&path).unwrap(), (2, 2));
        file.set_len(MAX_FILE_LEN + 1).unwrap();
        assert!(size_of_file(&path).is_err());
    }

    #[test]
    fn a_missing_file_is_an_error() {
        let dir = TempDir::new("missing");
        assert!(size_of_file(&dir.0.join("a.png")).is_err());
    }
}
