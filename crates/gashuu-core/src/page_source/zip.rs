//! A `PageSource` backed by a ZIP/CBZ archive over positional reads. The central
//! directory is parsed once. Each `read_bytes` clones the parsed archive,
//! sharing metadata and advancing its own cursor during parallel prefetch.
//!
//! Each `read_bytes` allocates a buffer for its entry. Concurrent prefetch
//! can hold multiple entry buffers in memory.
//!
//! The external `zip` crate is referenced as `::zip::` throughout because this
//! local module is also named `zip`; an unqualified `zip::` would resolve to
//! this module, not the crate.

use super::entry_policy::{
    cap_or_reject, classify_entry, has_image_ext, initial_capacity, EntryClass, MAX_ENTRY_BYTES,
};
#[cfg(not(target_arch = "wasm32"))]
use super::FileReadAt;
use super::{PageEntry, PageSource, ReadAt, ReadAtCursor};
use crate::error::CoreError;
use crate::ordering::natural_path_cmp;
use std::path::Path;
use std::sync::Arc;

/// Metadata for one image page resolved from the archive's central directory.
struct EntryMeta {
    /// Index into the archive's central directory for `by_index`.
    zip_index: usize,
    /// Safe display name resolved via `enclosed_name` (zip-slip rejected).
    /// The full path (e.g. `sub/3.png`) orders pages component by component.
    name: String,
}

/// A `PageSource` over a ZIP/CBZ archive with a stable, naturally ordered page list.
///
/// The parsed archive is shared across reads. A file-backed archive holds its
/// file handle for the lifetime of the source.
// Intentionally does NOT derive `Debug` (tests rely on this; matches `FolderSource`).
pub struct ZipSource {
    archive: ::zip::ZipArchive<ReadAtCursor>,
    entries: Vec<EntryMeta>,
    skipped: usize,
}

impl ZipSource {
    /// Open an archive and index its image pages with the default size ceiling.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open(path: impl AsRef<Path>) -> Result<Self, CoreError> {
        Self::from_read_at(Arc::new(FileReadAt::open(path.as_ref())?))
    }

    /// Open an archive from a positional byte source and index its image pages.
    pub fn from_read_at(src: Arc<dyn ReadAt>) -> Result<Self, CoreError> {
        Self::from_read_at_with_limit(src, MAX_ENTRY_BYTES)
    }

    #[cfg(all(test, not(target_arch = "wasm32")))]
    fn open_with_limit(path: impl AsRef<Path>, max: u64) -> Result<Self, CoreError> {
        Self::from_read_at_with_limit(Arc::new(FileReadAt::open(path.as_ref())?), max)
    }

    /// Open an archive, skipping entries whose declared uncompressed size exceeds `max`.
    fn from_read_at_with_limit(src: Arc<dyn ReadAt>, max: u64) -> Result<Self, CoreError> {
        let mut archive = ::zip::ZipArchive::new(ReadAtCursor::new(src))?;
        let mut entries = Vec::new();
        let mut skipped = 0usize;
        for i in 0..archive.len() {
            let entry = match archive.by_index(i) {
                Ok(e) => e,
                Err(_) => {
                    // A corrupt central-directory entry shouldn't doom the whole archive;
                    // skip it and surface the count (consistent with the skip policy).
                    skipped += 1;
                    continue;
                }
            };
            // `enclosed_name` == None => the name escapes the base dir (zip-slip),
            // is absolute, or otherwise unsafe to materialize as a path.
            let Some(safe) = entry.enclosed_name() else {
                if has_image_ext(Path::new(&*String::from_utf8_lossy(entry.name_raw()))) {
                    // Surface only image-looking malicious entries as skips; a
                    // stray unsafe non-image (e.g. metadata) is not user-visible.
                    skipped += 1;
                }
                continue;
            };
            // Shared page-membership decision: flatten any image at any depth into a page
            // (CBZs wrap pages in folders); the zip-slip guard + `by_index` stay zip-specific.
            match classify_entry(&safe, entry.is_dir(), entry.size(), max) {
                EntryClass::Page => entries.push(EntryMeta {
                    zip_index: i,
                    name: safe.to_string_lossy().into_owned(),
                }),
                EntryClass::Skip => skipped += 1,
                EntryClass::Ignore => {}
            }
        }
        entries.sort_by(|a, b| natural_path_cmp(&a.name, &b.name));
        Ok(Self {
            archive,
            entries,
            skipped,
        })
    }

    /// Read the bytes of page `index`, capping the read at `max` uncompressed
    /// bytes regardless of the entry's declared size (defends against a header
    /// that lies about its size).
    fn read_entry(&self, index: usize, max: u64) -> Result<Vec<u8>, CoreError> {
        let meta = self.entries.get(index).ok_or(CoreError::IndexOutOfRange {
            index,
            len: self.entries.len(),
        })?;
        let mut archive = self.archive.clone();
        let entry = archive.by_index(meta.zip_index)?;
        // Pre-size from a BOUNDED hint, never from the entry's declared size: a hostile
        // header can claim MAX_ENTRY_BYTES from a KB-sized file and, under rayon prefetch
        // (radius <= 5 => up to 11 concurrent reads), turn that into GiBs of transient
        // allocation. `cap_or_reject`'s `take(max + 1)` + length check is the real cap;
        // the Vec grows with the bytes actually read.
        let capacity_hint = initial_capacity(entry.size());
        cap_or_reject(entry, &meta.name, max, capacity_hint)
    }
}

impl PageSource for ZipSource {
    fn list_pages(&self) -> Vec<PageEntry> {
        self.entries
            .iter()
            .map(|m| PageEntry {
                // ZIP entries have no filesystem path; the flattened entry name is
                // the page's identity. Bytes are retrieved via `read_bytes(index)`.
                name: m.name.clone(),
            })
            .collect()
    }

    fn read_bytes(&self, index: usize) -> Result<Vec<u8>, CoreError> {
        self.read_entry(index, MAX_ENTRY_BYTES)
    }

    fn skipped_count(&self) -> usize {
        self.skipped
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::page_source::entry_policy::INITIAL_READ_CAPACITY;
    use std::io::{Cursor, Write};
    use tempfile::NamedTempFile;

    /// Encode a 2x2 RGBA PNG into a byte vector for use as a fixture page.
    fn tiny_png() -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]));
        let mut bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        bytes
    }

    /// Write a CBZ (ZIP) tempfile from `(name, bytes)` entries using `Stored`
    /// compression so byte sizes are predictable and no deflate feature is
    /// required. Returns the open temp file (kept alive by the caller so the
    /// path stays valid).
    fn write_cbz(entries: &[(&str, Vec<u8>)]) -> NamedTempFile {
        let tmp = NamedTempFile::new().unwrap();
        // Reopen the underlying file handle for writing without consuming the
        // NamedTempFile (so it isn't deleted while we still hold the path).
        let file = tmp.reopen().unwrap();
        let mut writer = ::zip::ZipWriter::new(file);
        let options = ::zip::write::SimpleFileOptions::default()
            .compression_method(::zip::CompressionMethod::Stored);
        for (name, bytes) in entries {
            writer.start_file(*name, options).unwrap();
            writer.write_all(bytes).unwrap();
        }
        writer.finish().unwrap();
        tmp
    }

    fn names(src: &ZipSource) -> Vec<String> {
        src.list_pages().into_iter().map(|p| p.name).collect()
    }

    /// Test helper: open an archive indexing EVERY non-dir, in-bounds entry
    /// regardless of extension, so size-boundary tests can use plain `.bin`
    /// fixtures with exact byte counts (Stored compression). Mirrors
    /// `open_with_limit` but without the image-extension filter.
    fn open_all_entries(path: &Path) -> ZipSource {
        let cursor = ReadAtCursor::new(Arc::new(FileReadAt::open(path).unwrap()));
        let mut archive = ::zip::ZipArchive::new(cursor).unwrap();
        let mut entries = Vec::new();
        for i in 0..archive.len() {
            let entry = archive.by_index(i).unwrap();
            let Some(safe) = entry.enclosed_name() else {
                continue;
            };
            if entry.is_dir() {
                continue;
            }
            entries.push(EntryMeta {
                zip_index: i,
                name: safe.to_string_lossy().into_owned(),
            });
        }
        entries.sort_by(|a, b| natural_path_cmp(&a.name, &b.name));
        ZipSource {
            archive,
            entries,
            skipped: 0,
        }
    }

    #[test]
    fn zip_lists_padded_chapter_folders_contiguously() {
        let mut expected = Vec::new();
        image::RgbaImage::new(1, 1)
            .write_to(&mut Cursor::new(&mut expected), image::ImageFormat::Png)
            .unwrap();
        let cbz = write_cbz(&[
            ("1/c.png", tiny_png()),
            ("01/b.png", expected.clone()),
            ("1/a.png", tiny_png()),
        ]);
        let src = ZipSource::open(cbz.path()).unwrap();
        let pages = names(&src);
        let paths: Vec<_> = pages.iter().map(Path::new).collect();
        assert_eq!(paths, ["01/b.png", "1/a.png", "1/c.png"].map(Path::new));
        assert_eq!(src.read_bytes(0).unwrap(), expected);
    }

    #[test]
    fn from_read_at_matches_open() {
        let cbz = write_cbz(&[
            ("10.png", vec![10; 64]),
            ("sub/2.png", vec![2; 128]),
            ("1.png", vec![1; 256]),
            ("notes.txt", b"ignored".to_vec()),
        ]);
        let bytes = Arc::<[u8]>::from(std::fs::read(cbz.path()).unwrap());
        let file_source = ZipSource::open(cbz.path()).unwrap();
        let memory_source = ZipSource::from_read_at(Arc::new(bytes)).unwrap();

        let pages = file_source.list_pages();
        assert_eq!(memory_source.list_pages(), pages);
        for index in 0..pages.len() {
            assert_eq!(
                memory_source.read_bytes(index).unwrap(),
                file_source.read_bytes(index).unwrap()
            );
        }
    }

    #[test]
    fn concurrent_read_bytes_from_one_source() {
        let cbz = write_cbz(&[
            ("2.png", vec![2; 16_384]),
            ("1.png", vec![1; 32_768]),
            ("3.png", vec![3; 65_536]),
        ]);
        let bytes = Arc::<[u8]>::from(std::fs::read(cbz.path()).unwrap());
        let source = ZipSource::from_read_at(Arc::new(bytes)).unwrap();
        let expected: Vec<_> = (0..source.list_pages().len())
            .map(|index| source.read_bytes(index).unwrap())
            .collect();

        let start = std::sync::Barrier::new(8);
        std::thread::scope(|scope| {
            let (source, expected, start) = (&source, &expected, &start);
            for thread_index in 0..8 {
                scope.spawn(move || {
                    start.wait();
                    for page in 0..expected.len() {
                        let index = (page + thread_index) % expected.len();
                        assert_eq!(source.read_bytes(index).unwrap(), expected[index]);
                    }
                });
            }
        });
    }

    #[cfg(unix)]
    #[test]
    fn read_bytes_does_not_reopen_the_path() {
        let expected = tiny_png();
        let cbz = write_cbz(&[("1.png", expected.clone())]);
        let source = ZipSource::open(cbz.path()).unwrap();
        cbz.close().unwrap();

        assert_eq!(source.read_bytes(0).unwrap(), expected);
    }

    #[test]
    fn lists_images_only_flattened_in_natural_order() {
        let png = tiny_png();
        let cbz = write_cbz(&[
            ("10.png", png.clone()),
            ("2.png", png.clone()),
            ("1.png", png.clone()),
            ("a.jpg", png.clone()),
            ("notes.txt", b"hello".to_vec()),
            ("sub/3.png", png.clone()),
        ]);
        let src = ZipSource::open(cbz.path()).unwrap();

        // Build the expected order by applying real `natural_path_cmp` to the surviving names,
        // so the test pins "natural order" not a hardcoded guess about the `sub/` prefix.
        let mut expected = vec!["1.png", "2.png", "10.png", "a.jpg", "sub/3.png"];
        expected.sort_by(|a, b| natural_path_cmp(a, b));
        let expected: Vec<String> = expected.into_iter().map(String::from).collect();

        assert_eq!(names(&src), expected);
        assert_eq!(src.skipped_count(), 0);
        // Sanity: notes.txt never appears regardless of sort order.
        assert!(!names(&src).iter().any(|n| n == "notes.txt"));
        // Sanity: the nested image survives flattening.
        assert!(names(&src).iter().any(|n| n == "sub/3.png"));
    }

    #[test]
    fn mixed_case_page_names_list_in_numeric_order() {
        let png = tiny_png();
        let cbz = write_cbz(&[
            ("page2.png", png.clone()),
            ("Page10.png", png.clone()),
            ("PAGE1.png", png),
        ]);
        let src = ZipSource::open(cbz.path()).unwrap();

        assert_eq!(names(&src), vec!["PAGE1.png", "page2.png", "Page10.png"]);
    }

    #[test]
    fn listing_is_not_truncated_for_a_complete_zip() {
        let cbz = write_cbz(&[("1.png", tiny_png())]);
        let src = ZipSource::open(cbz.path()).unwrap();

        assert!(!src.listing_truncated());
    }

    #[test]
    fn avif_entries_are_indexed_as_pages() {
        // Open-time filtering is extension-only (bytes are never decoded at open), so PNG
        // bytes under an `.avif` name suffice (same precedent as the `a.jpg` fixture).
        let cbz = write_cbz(&[("1.avif", tiny_png()), ("notes.txt", b"x".to_vec())]);
        let src = ZipSource::open(cbz.path()).unwrap();

        assert_eq!(names(&src), vec!["1.avif".to_string()]);
        assert_eq!(src.skipped_count(), 0);
    }

    #[test]
    fn macos_metadata_entries_are_excluded_without_counting() {
        let png = tiny_png();
        // The AppleDouble carries a `.jpg` name and (via case-insensitive natural order)
        // sorts AHEAD of `Manga/001.jpg`, so before the fix it became an undecodable page 0.
        let cbz = write_cbz(&[
            ("__MACOSX/Manga/._001.jpg", b"AppleDouble noise".to_vec()),
            ("Manga/001.jpg", png.clone()),
            ("Manga/002.jpg", png.clone()),
        ]);
        let src = ZipSource::open(cbz.path()).unwrap();

        let listed = names(&src);
        // Only the real images survive, in natural order.
        assert_eq!(
            listed,
            vec!["Manga/001.jpg".to_string(), "Manga/002.jpg".to_string()]
        );
        // The AppleDouble must be entirely absent from the page list.
        assert!(!listed.iter().any(|n| n.contains("__MACOSX")));
        assert!(!listed.iter().any(|n| n.contains("._")));
        // Page 0 is the real first page, not the resource fork.
        assert_eq!(listed[0], "Manga/001.jpg");
        // Metadata is expected noise, not a skip.
        assert_eq!(src.skipped_count(), 0);
    }

    #[test]
    fn zip_slip_entry_is_rejected_and_counted() {
        let png = tiny_png();
        let cbz = write_cbz(&[("1.png", png.clone()), ("../evil.png", png.clone())]);
        let src = ZipSource::open(cbz.path()).unwrap();

        let listed = names(&src);
        assert!(!listed.iter().any(|n| n.contains("evil")));
        assert_eq!(listed, vec!["1.png".to_string()]);
        // The fixture has exactly one unsafe image entry.
        assert_eq!(src.skipped_count(), 1);
    }

    #[test]
    fn unsafe_non_image_entry_is_not_counted_as_skipped() {
        // Only image-looking malicious entries inflate `skipped_count()`. A zip-slip entry
        // that is NOT an image is expected noise: silently ignored, not surfaced as a skip.
        let png = tiny_png();
        let cbz = write_cbz(&[("1.png", png), ("../secrets.txt", b"top secret".to_vec())]);
        let src = ZipSource::open(cbz.path()).unwrap();

        assert_eq!(names(&src), vec!["1.png".to_string()]);
        assert_eq!(src.skipped_count(), 0);
    }

    #[test]
    fn open_size_boundary_is_inclusive() {
        // Open-time mirror of read_entry_size_boundary_is_inclusive: an image entry of
        // EXACTLY `max` declared bytes is kept (check is `> max`), `max + 1` is skipped.
        const MAX: u64 = 64;

        // Exactly `max` bytes → kept, not counted as skipped.
        let exact_cbz = write_cbz(&[("1.png", vec![0u8; MAX as usize])]);
        let exact = ZipSource::open_with_limit(exact_cbz.path(), MAX).unwrap();
        assert_eq!(exact.list_pages().len(), 1);
        assert_eq!(exact.skipped_count(), 0);

        // `max + 1` bytes → skipped at open.
        let over_cbz = write_cbz(&[("1.png", vec![0u8; MAX as usize + 1])]);
        let over = ZipSource::open_with_limit(over_cbz.path(), MAX).unwrap();
        assert!(over.list_pages().is_empty());
        assert_eq!(over.skipped_count(), 1);
    }

    #[test]
    fn read_bytes_round_trips_and_decodes() {
        let png = tiny_png();
        let cbz = write_cbz(&[("1.png", png.clone())]);
        let src = ZipSource::open(cbz.path()).unwrap();

        let bytes = src.read_bytes(0).unwrap();
        assert_eq!(bytes, png, "stored entry must round-trip byte-for-byte");
        // The bytes must remain decodable through the normal decode path.
        let decoded = crate::image_ops::decode(&bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (2, 2));
    }

    #[test]
    fn read_entry_grows_past_the_initial_capacity_hint() {
        let expected = vec![7u8; INITIAL_READ_CAPACITY + 1];
        let cbz = write_cbz(&[("big.bin", expected.clone())]);
        let src = open_all_entries(cbz.path());

        let actual = src.read_entry(0, MAX_ENTRY_BYTES).unwrap();
        assert_eq!(actual.len(), INITIAL_READ_CAPACITY + 1);
        assert_eq!(actual, expected);
    }

    #[test]
    fn read_bytes_out_of_range_errors() {
        let png = tiny_png();
        let cbz = write_cbz(&[("1.png", png)]);
        let src = ZipSource::open(cbz.path()).unwrap();

        let err = src.read_bytes(99).unwrap_err();
        assert!(matches!(
            err,
            CoreError::IndexOutOfRange { index: 99, len: 1 }
        ));
    }

    #[test]
    fn open_skips_entry_over_declared_size_limit() {
        // A PNG is comfortably larger than 10 bytes, so a 10-byte ceiling at
        // open time skips it (declared-size tier).
        let png = tiny_png();
        assert!(png.len() as u64 > 10, "fixture must exceed the test limit");
        let cbz = write_cbz(&[("big.png", png)]);

        let src = ZipSource::open_with_limit(cbz.path(), 10).unwrap();
        assert!(src.list_pages().is_empty());
        assert_eq!(src.skipped_count(), 1);
    }

    #[test]
    fn read_entry_over_actual_size_limit_errors() {
        // Open with a generous limit so the entry passes indexing, then read through a
        // tiny per-read cap to exercise the read-time actual-byte tier independently.
        let png = tiny_png();
        assert!(png.len() as u64 > 10);
        let cbz = write_cbz(&[("p.png", png)]);

        let src = ZipSource::open(cbz.path()).unwrap();
        assert_eq!(src.list_pages().len(), 1);

        let err = src.read_entry(0, 10).unwrap_err();
        match err {
            CoreError::EntryTooLarge { name, max } => {
                assert_eq!(name, "p.png");
                assert_eq!(max, 10);
            }
            other => panic!("expected EntryTooLarge, got {other:?}"),
        }
    }

    #[test]
    fn read_entry_size_boundary_is_inclusive() {
        // An entry of exactly `max` bytes must read OK; `max + 1` must error. Stored keeps
        // size == input length; non-image `.bin` via `open_all_entries` targets both by index.
        const MAX: u64 = 32;
        let exact = vec![7u8; MAX as usize];
        let over = vec![7u8; MAX as usize + 1];
        let cbz = write_cbz(&[("exact.bin", exact.clone()), ("over.bin", over)]);

        let src = open_all_entries(cbz.path());
        // entries are sorted by natural name: "exact.bin" < "over.bin".
        assert_eq!(names(&src), vec!["exact.bin", "over.bin"]);

        let ok = src.read_entry(0, MAX).unwrap();
        assert_eq!(ok.len() as u64, MAX);

        let err = src.read_entry(1, MAX).unwrap_err();
        assert!(matches!(err, CoreError::EntryTooLarge { max: MAX, .. }));
    }

    #[test]
    fn open_corrupt_archive_errors() {
        let mut tmp = NamedTempFile::new().unwrap();
        tmp.write_all(b"this is not a zip archive at all").unwrap();
        tmp.flush().unwrap();

        // `ZipSource` does not implement `Debug`, so `unwrap_err` is unavailable;
        // match on the result to extract the error instead.
        let Err(err) = ZipSource::open(tmp.path()) else {
            panic!("expected a Zip error opening a corrupt archive");
        };
        assert!(matches!(err, CoreError::Zip(_)));
    }

    #[test]
    fn open_missing_file_errors_as_io() {
        // `ZipSource` does not implement `Debug`, so `unwrap_err` is unavailable;
        // match on the result to extract the error instead.
        let Err(err) = ZipSource::open("/nonexistent/does-not-exist.cbz") else {
            panic!("expected an I/O error opening a missing file");
        };
        assert!(matches!(err, CoreError::Io(_)));
    }
}
