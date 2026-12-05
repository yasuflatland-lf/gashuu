use super::{ClearCacheReport, PruneReport};
use crate::{
    BookFingerprint, BookId, ContentStamp, DecodedImage, FsThumbStore, NullThumbStore, ThumbSlot,
    ThumbStore,
};
use std::io::Write;
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};
use tempfile::tempdir;

// These fixtures use bare keys to seed and inspect legacy cache filenames.
impl FsThumbStore {
    fn put_by_key(&self, key: &str, img: &DecodedImage) -> Result<(), crate::CoreError> {
        self.put_by_file_name(&format!("{key}.qoi"), img)
    }

    fn get_by_key(&self, key: &str) -> Option<DecodedImage> {
        self.get_by_file_name(&format!("{key}.qoi"))
    }
}

/// A pre-#846 single-hash desktop cover key (no `<path hash>-` prefix).
const LEGACY_KEY: &str = "8888a774ce848046";

mod props {
    use super::*;
    use proptest::prelude::*;

    fn thumbnail_path() -> impl Strategy<Value = String> {
        prop_oneof![
            4 => prop::collection::vec(any::<char>(), 0..40)
                .prop_map(|chars| chars.into_iter().collect::<String>()),
            1 => Just("book.cbz".to_owned()),
            1 => Just("/本/本.cbz".to_owned()),
            1 => Just("/books/with spaces.cbz".to_owned()),
        ]
    }

    proptest! {
        #[test]
        fn prop_thumbnail_names_follow_the_recipe(
            path in thumbnail_path(),
            secs in prop_oneof![4 => any::<i64>(), 1 => Just(i64::MIN), 1 => Just(i64::MAX)],
            nanos in 0u32..1_000_000_000,
            len in any::<u64>(),
            side in prop_oneof![4 => any::<u32>(), 1 => Just(160), 1 => Just(512)],
            page in prop_oneof![4 => any::<usize>(), 1 => Just(0), 1 => Just(usize::MAX)],
        ) {
            let path = Path::new(&path);
            let path_bytes = path.as_os_str().as_encoded_bytes().iter().copied();
            let fold = |hash: u64, byte: u8| (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
            let basis = 0xcbf2_9ce4_8422_2325_u64;
            let book = path_bytes.clone().fold(basis, fold);
            let fp = BookFingerprint::of_path(path, ContentStamp::new(secs, nanos, len));
            for (slot, page) in [(ThumbSlot::Cover, None), (ThumbSlot::Page(page), Some(page as u64))] {
                let entry = path_bytes.clone()
                    .chain(secs.to_le_bytes())
                    .chain(nanos.to_le_bytes())
                    .chain(len.to_le_bytes())
                    .chain(side.to_le_bytes())
                    .chain(page.into_iter().flat_map(u64::to_le_bytes))
                    .fold(basis, fold);
                let name = slot.file_name(fp, side);
                prop_assert_eq!(&name, &format!("{book:016x}-{entry:016x}.qoi"));
                prop_assert_eq!(name.len(), 37);
            }
        }
    }
}

#[test]
fn fc14_same_mtime_new_content_misses() {
    let dir = tempdir().unwrap();
    let store = FsThumbStore::with_dir(dir.path().join("cache"));
    let path = dir.path().join("book.cbz");
    let mtime = UNIX_EPOCH + Duration::from_secs(1_000);
    std::fs::write(&path, b"AAAA").unwrap();
    set_mtime(&path, mtime);
    let id = BookId::from_canonical_path(&path).unwrap();
    let fp1 = store.fingerprint(&id);
    store
        .put(fp1, ThumbSlot::Cover, 512, &tiny_decoded_image())
        .unwrap();

    std::fs::write(&path, b"BBBBB").unwrap();
    set_mtime(&path, mtime);
    let fp2 = store.fingerprint(&id);
    assert_ne!(fp1, fp2);
    assert!(store.get(fp2, ThumbSlot::Cover, 512).is_none());
}

#[test]
fn fc14_same_second_rewrite_misses_when_the_fs_keeps_nanos() {
    let dir = tempdir().unwrap();
    let store = FsThumbStore::with_dir(dir.path().join("cache"));
    let path = dir.path().join("book.cbz");
    let mtime = UNIX_EPOCH + Duration::from_secs(1_000);
    std::fs::write(&path, b"AAAA").unwrap();
    set_mtime(&path, mtime);
    let id = BookId::from_canonical_path(&path).unwrap();
    let before = path.metadata().unwrap().modified().unwrap();
    let fp1 = store.fingerprint(&id);

    std::fs::write(&path, b"BBBB").unwrap();
    set_mtime(&path, mtime + Duration::from_millis(500));
    let after = path.metadata().unwrap().modified().unwrap();
    if before != after {
        assert_ne!(fp1, store.fingerprint(&id));
    }
}

#[test]
fn null_store_is_inert() {
    let store = NullThumbStore;
    let id = BookId::new("immutable:本");
    let fp = store.fingerprint(&id);
    assert_eq!(fp, BookFingerprint::of_id(&id));
    for slot in [ThumbSlot::Cover, ThumbSlot::Page(3)] {
        store.put(fp, slot, 160, &tiny_decoded_image()).unwrap();
        assert!(store.get(fp, slot, 160).is_none());
    }
    assert_eq!(store.purge_book(&id), 0);
    assert_eq!(store.clear(), ClearCacheReport::default());
    assert_eq!(store.prune(0), PruneReport::default());
}

/// Set `path`'s mtime to the exact `target` instant. Tests needing EQUAL
/// mtimes across files must share one target (two `now()` reads differ).
fn set_mtime(path: &Path, target: std::time::SystemTime) {
    std::fs::File::options()
        .write(true)
        .open(path)
        .and_then(|f| f.set_modified(target))
        .expect("set fixture mtime");
}

/// Back-date `path`'s mtime by `secs_ago` seconds, so a test controls the
/// eviction order `prune` sees (and the age `get`'s touch must advance).
fn back_date(path: &Path, secs_ago: u64) {
    let target = super::fs_clock_now() - std::time::Duration::from_secs(secs_ago);
    set_mtime(path, target);
}

/// On-disk size of the cached QOI file for `key` (seeded via `put`).
fn qoi_size(dir: &Path, key: &str) -> u64 {
    std::fs::metadata(dir.join(format!("{key}.qoi")))
        .expect("seeded qoi exists")
        .len()
}

/// Synthesize a tiny 2x3 solid-red RGBA DecodedImage in memory (no files).
/// Canonical in-test fixture for FsThumbStore round-trip tests.
fn tiny_decoded_image() -> DecodedImage {
    // 2 x 3 x 4 bytes = 24 bytes of solid red RGBA.
    let rgba = [255u8, 0, 0, 255].repeat(2 * 3);
    DecodedImage::new(rgba, 2, 3).expect("valid 2x3 RGBA")
}

/// Encode `img` as VALID legacy PNG bytes — the format the cache wrote before
/// the QOI switch. Used to seed `.png` files for the migration tests so a miss
/// can only come from the new extension, never a decode failure.
fn encode_png_for_test(img: &DecodedImage) -> Vec<u8> {
    let raw = image::RgbaImage::from_raw(img.width(), img.height(), img.rgba().to_vec())
        .expect("valid RGBA buffer");
    let mut png_bytes: Vec<u8> = Vec::new();
    image::DynamicImage::ImageRgba8(raw)
        .write_to(
            &mut std::io::Cursor::new(&mut png_bytes),
            image::ImageFormat::Png,
        )
        .expect("PNG encode");
    png_bytes
}

#[test]
fn put_creates_directory_if_absent() {
    let dir = tempdir().unwrap();
    let nested = dir.path().join("nested_subdir");
    assert!(
        !nested.exists(),
        "pre-condition: nested_subdir must not exist"
    );
    let cache = FsThumbStore::with_dir(nested.clone());
    cache
        .put_by_key("abc123", &tiny_decoded_image())
        .expect("put should succeed");
    assert!(nested.exists(), "put must create the target directory");
}

#[test]
fn put_writes_key_dot_qoi_inside_dir() {
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().to_path_buf());
    let key = "cafebabe12345678";
    cache
        .put_by_key(key, &tiny_decoded_image())
        .expect("put must succeed");
    let expected_path = dir.path().join(format!("{key}.qoi"));
    assert!(
        expected_path.exists(),
        "expected file at {expected_path:?} to exist"
    );
}

#[test]
fn get_missing_key_returns_none() {
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().to_path_buf());
    assert!(cache.get_by_key("nonexistent_key").is_none());
}

#[test]
fn get_corrupt_file_returns_none() {
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().to_path_buf());
    let key = "deadbeef01234567";
    let path = dir.path().join(format!("{key}.qoi"));
    std::fs::write(&path, b"this is not a QOI").unwrap();
    assert!(cache.get_by_key(key).is_none());
}

#[test]
fn get_ignores_legacy_png_as_a_clean_miss() {
    // A `.png` from a prior build is never read under the new `.qoi` extension: the
    // lookup misses (file later reclaimed by prune/clear), so it regenerates as `.qoi`.
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().to_path_buf());
    let key = "1234567890abcdef";
    // Seed a VALID legacy PNG so a miss can only come from the extension,
    // not from a decode failure.
    let legacy = encode_png_for_test(&tiny_decoded_image());
    std::fs::write(dir.path().join(format!("{key}.png")), &legacy).unwrap();

    assert!(
        cache.get_by_key(key).is_none(),
        "a legacy .png must be a clean miss under the .qoi extension"
    );
}

#[test]
fn put_get_roundtrip_preserves_dims_and_bytes() {
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().to_path_buf());
    let original = tiny_decoded_image();
    cache
        .put_by_key("roundtrip_key", &original)
        .expect("put must succeed");

    let retrieved = cache
        .get_by_key("roundtrip_key")
        .expect("get must return Some after put");
    assert_eq!(retrieved.width(), original.width(), "width mismatch");
    assert_eq!(retrieved.height(), original.height(), "height mismatch");
    assert_eq!(retrieved.rgba(), original.rgba(), "RGBA bytes mismatch");
}

#[test]
fn put_twice_same_key_returns_latest_image() {
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().to_path_buf());

    // First write: the 2x3 solid-red fixture.
    cache
        .put_by_key("overwrite_key", &tiny_decoded_image())
        .expect("first put");

    // Second write to the SAME key with different bytes AND dimensions.
    let second_rgba = [0u8, 0, 255, 255].repeat(4 * 2); // solid blue, 4x2
    let second = DecodedImage::new(second_rgba, 4, 2).expect("valid 4x2 RGBA");
    cache
        .put_by_key("overwrite_key", &second)
        .expect("second put");

    let retrieved = cache
        .get_by_key("overwrite_key")
        .expect("get after overwrite");
    assert_eq!(retrieved.width(), 4, "overwrite must update width");
    assert_eq!(retrieved.height(), 2, "overwrite must update height");
    assert_eq!(
        retrieved.rgba(),
        second.rgba(),
        "overwrite must return the latest bytes"
    );
}

#[test]
fn fc09_purge_book_after_the_file_is_deleted() {
    let dir = tempdir().unwrap();
    let cache = dir.path().join("cache");
    let store = FsThumbStore::with_dir(cache.clone());
    let path = dir.path().join("book.cbz");
    std::fs::write(&path, b"book").unwrap();
    let id = BookId::from_canonical_path(&path).unwrap();
    let fp = store.fingerprint(&id);
    let image = tiny_decoded_image();
    for (slot, side) in [
        (ThumbSlot::Cover, 512),
        (ThumbSlot::Page(0), 160),
        (ThumbSlot::Page(1), 160),
    ] {
        store.put(fp, slot, side, &image).unwrap();
    }

    std::fs::remove_file(&path).unwrap();
    assert_eq!(store.purge_book(&id), 3);
    assert!(std::fs::read_dir(cache).unwrap().all(|entry| {
        entry
            .unwrap()
            .path()
            .extension()
            .is_none_or(|ext| ext != "qoi")
    }));
}

#[test]
fn purge_book_after_the_content_changed() {
    let dir = tempdir().unwrap();
    let store = FsThumbStore::with_dir(dir.path().join("cache"));
    let path = dir.path().join("book.cbz");
    std::fs::write(&path, b"book").unwrap();
    let id = BookId::from_canonical_path(&path).unwrap();
    let fp = store.fingerprint(&id);
    store
        .put(fp, ThumbSlot::Cover, 512, &tiny_decoded_image())
        .unwrap();

    std::fs::File::options()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(b"!")
        .unwrap();
    assert_eq!(store.purge_book(&id), 1);
    assert!(store.get(fp, ThumbSlot::Cover, 512).is_none());
}

#[test]
fn purge_book_keeps_other_books_legacy_and_foreign_files() {
    let dir = tempdir().unwrap();
    let store = FsThumbStore::with_dir(dir.path().to_owned());
    let a = BookId::new("/books/a.cbz");
    let b = BookId::new("/books/b.cbz");
    let a_fp = store.fingerprint(&a);
    let b_fp = store.fingerprint(&b);
    let image = tiny_decoded_image();
    store.put(a_fp, ThumbSlot::Cover, 512, &image).unwrap();
    store.put(a_fp, ThumbSlot::Page(9), 200, &image).unwrap();
    store.put(b_fp, ThumbSlot::Cover, 512, &image).unwrap();
    let legacy = dir.path().join(format!("{LEGACY_KEY}.qoi"));
    let foreign = dir.path().join("notes.txt");
    std::fs::write(&legacy, b"legacy").unwrap();
    std::fs::write(&foreign, b"notes").unwrap();

    assert_eq!(store.purge_book(&a), 2);
    assert!(store.get(a_fp, ThumbSlot::Cover, 512).is_none());
    assert!(store.get(a_fp, ThumbSlot::Page(9), 200).is_none());
    assert!(store.get(b_fp, ThumbSlot::Cover, 512).is_some());
    assert!(legacy.is_file());
    assert!(foreign.is_file());
}

#[test]
fn prune_evicts_legacy_names_before_live_entries() {
    let dir = tempdir().unwrap();
    let store = FsThumbStore::with_dir(dir.path().to_owned());
    let fp = store.fingerprint(&BookId::new("/books/a.cbz"));
    let legacy = dir.path().join(format!("{LEGACY_KEY}.qoi"));
    let live = dir.path().join(ThumbSlot::Cover.file_name(fp, 512));
    let image = tiny_decoded_image();
    store.put_by_key(LEGACY_KEY, &image).unwrap();
    back_date(&legacy, 24 * 60 * 60);
    store.put(fp, ThumbSlot::Cover, 512, &image).unwrap();
    let size = live.metadata().unwrap().len();

    assert_eq!(store.prune(size).removed_files, 1);
    assert!(!legacy.exists());
    assert!(live.is_file());
}

#[test]
fn clear_missing_dir_returns_zero_report() {
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().join("never_created"));

    let report = cache.clear();

    assert_eq!(
        report,
        ClearCacheReport::default(),
        "missing cache dir clears successfully with a zero report"
    );
}

#[test]
fn clear_removes_owned_cache_files_and_reports_them() {
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().to_path_buf());
    cache
        .put_by_key("aaaa", &tiny_decoded_image())
        .expect("seed qoi");
    cache
        .put_by_key("bbbb", &tiny_decoded_image())
        .expect("seed qoi");
    // A `write_atomic` temp uses the `.tmpXXXXXX` prefix shape.
    let tmp = dir.path().join(".tmpcccc01");
    std::fs::write(&tmp, b"interrupted cache write").unwrap();
    let expected_bytes =
        qoi_size(dir.path(), "aaaa") + qoi_size(dir.path(), "bbbb") + tmp.metadata().unwrap().len();

    let report = cache.clear();

    assert_eq!(report.removed_files, 3);
    assert_eq!(report.removed_bytes, expected_bytes);
    assert!(cache.get_by_key("aaaa").is_none());
    assert!(cache.get_by_key("bbbb").is_none());
    assert!(!tmp.exists(), "cache temp files are owned entries too");
}

#[test]
fn clear_keeps_foreign_files_and_nested_entries() {
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().to_path_buf());
    cache
        .put_by_key("aaaa", &tiny_decoded_image())
        .expect("seed qoi");
    let stray = dir.path().join("README.txt");
    std::fs::write(&stray, b"not a cache entry").unwrap();
    let nested = dir.path().join("nested");
    std::fs::create_dir(&nested).unwrap();
    let nested_qoi = nested.join("inside.qoi");
    std::fs::write(&nested_qoi, b"nested foreign content").unwrap();

    let report = cache.clear();

    assert_eq!(
        report.removed_files, 1,
        "only the top-level owned qoi is removed"
    );
    assert!(stray.exists(), "foreign files in the cache dir survive");
    assert!(
        nested_qoi.exists(),
        "clear does not recurse into directories"
    );
}

#[test]
fn prune_missing_dir_returns_zero_report() {
    // First launch: the cache directory was never written. Prune must be a
    // no-op zero report, never an error or a panic.
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().join("never_created"));

    let report = cache.prune(0);

    assert_eq!(report, PruneReport::default(), "missing dir prunes nothing");
}

#[test]
fn prune_under_cap_removes_nothing() {
    // Total payload exactly at the cap: nothing is evicted and the report
    // carries the surviving total so the caller can log it.
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().to_path_buf());
    cache
        .put_by_key("aaaa", &tiny_decoded_image())
        .expect("seed");
    cache
        .put_by_key("bbbb", &tiny_decoded_image())
        .expect("seed");
    let total = qoi_size(dir.path(), "aaaa") + qoi_size(dir.path(), "bbbb");

    let report = cache.prune(total);

    assert_eq!(report.removed_files, 0, "at-cap total evicts nothing");
    assert_eq!(report.removed_bytes, 0);
    assert_eq!(report.retained_bytes, total, "report carries the total");
    assert!(cache.get_by_key("aaaa").is_some(), "both entries survive");
    assert!(cache.get_by_key("bbbb").is_some());
}

#[test]
fn prune_over_cap_removes_oldest_first_until_under_cap() {
    // Three entries, distinct ages. A cap that fits exactly the two newest
    // must evict ONLY the oldest, and the report carries the exact numbers.
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().to_path_buf());
    for (key, age) in [("oldest", 3000), ("middle", 2000), ("newest", 1000)] {
        cache.put_by_key(key, &tiny_decoded_image()).expect("seed");
        back_date(&dir.path().join(format!("{key}.qoi")), age);
    }
    let oldest = qoi_size(dir.path(), "oldest");
    let cap = qoi_size(dir.path(), "middle") + qoi_size(dir.path(), "newest");

    let report = cache.prune(cap);

    assert_eq!(report.removed_files, 1, "only the oldest is evicted");
    assert_eq!(report.removed_bytes, oldest);
    assert_eq!(report.retained_bytes, cap, "survivors sum to the cap");
    assert!(cache.get_by_key("oldest").is_none(), "oldest entry is gone");
    assert!(
        cache.get_by_key("middle").is_some(),
        "newer entries survive"
    );
    assert!(cache.get_by_key("newest").is_some());
}

#[test]
fn prune_equal_mtime_tie_breaks_by_file_name() {
    // Two entries with the SAME mtime and a cap that fits only one: the file-name
    // tie-break makes eviction deterministic (ascending name, so "aaaa.qoi" first).
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().to_path_buf());
    // ONE shared instant: per-file `now()` reads would differ by microseconds
    // and turn this into an mtime-order test instead of a tie-break test.
    let shared = super::fs_clock_now() - std::time::Duration::from_secs(2000);
    for key in ["bbbb", "aaaa"] {
        cache.put_by_key(key, &tiny_decoded_image()).expect("seed");
        set_mtime(&dir.path().join(format!("{key}.qoi")), shared);
    }
    let cap = qoi_size(dir.path(), "bbbb");

    let report = cache.prune(cap);

    assert_eq!(report.removed_files, 1);
    assert!(
        cache.get_by_key("aaaa").is_none(),
        "name tie-break evicts aaaa first"
    );
    assert!(cache.get_by_key("bbbb").is_some());
}

#[test]
fn prune_zero_cap_removes_all_qois() {
    // Degenerate cap: every cached QOI goes; the directory itself stays.
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().to_path_buf());
    cache
        .put_by_key("aaaa", &tiny_decoded_image())
        .expect("seed");
    cache
        .put_by_key("bbbb", &tiny_decoded_image())
        .expect("seed");

    let report = cache.prune(0);

    assert_eq!(report.removed_files, 2, "cap 0 evicts every entry");
    assert_eq!(report.retained_bytes, 0);
    assert!(cache.get_by_key("aaaa").is_none());
    assert!(cache.get_by_key("bbbb").is_none());
}

#[test]
fn prune_ignores_files_that_are_not_cache_entries() {
    // Safety pin: the sweep only deletes what the cache owns (`*.qoi`, legacy `*.png`,
    // stale tmp). A stray foreign file survives even a zero cap.
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().to_path_buf());
    let stray = dir.path().join("README.txt");
    std::fs::write(&stray, b"not a cache entry").unwrap();
    back_date(&stray, 9999);

    let report = cache.prune(0);

    assert_eq!(report.removed_files, 0, "foreign files are never touched");
    assert!(stray.exists(), "the stray file survives the sweep");
}

#[test]
fn prune_removes_stale_tmp_even_under_cap() {
    // A crash between `put`'s temp write and rename strands a `.tmpXXXXXX` temp. The
    // sweep reclaims tmp files past the stale threshold regardless of the cap.
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().to_path_buf());
    cache
        .put_by_key("aaaa", &tiny_decoded_image())
        .expect("seed");
    let stale_tmp = dir.path().join(".tmpdeadbeef");
    std::fs::write(&stale_tmp, b"torn write leftover").unwrap();
    back_date(&stale_tmp, 2 * 60 * 60); // 2 h old: well past the threshold

    let report = cache.prune(u64::MAX);

    assert_eq!(report.removed_files, 1, "the stale tmp is reclaimed");
    assert_eq!(report.removed_bytes, b"torn write leftover".len() as u64);
    assert!(!stale_tmp.exists(), "the stale tmp is gone");
    assert!(
        cache.get_by_key("aaaa").is_some(),
        "the cached QOI is untouched"
    );
}

#[test]
fn prune_keeps_fresh_tmp() {
    // A tmp file younger than the stale threshold may be an in-flight `put`
    // on another thread — the age guard protects it, even under a zero cap.
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().to_path_buf());
    let fresh_tmp = dir.path().join(".tmpcafebabe");
    std::fs::write(&fresh_tmp, b"write in flight").unwrap();

    let report = cache.prune(0);

    assert_eq!(report.removed_files, 0, "an in-flight tmp is protected");
    assert!(fresh_tmp.exists(), "the fresh tmp survives the sweep");
}

#[test]
fn prune_reclaims_tmp_with_mtime_far_in_the_future() {
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().to_path_buf());
    let future_tmp = dir.path().join(".tmpfuture");
    std::fs::write(&future_tmp, b"clock-skewed crash leftover").unwrap();
    set_mtime(
        &future_tmp,
        super::fs_clock_now() + std::time::Duration::from_secs(2 * 60 * 60),
    );

    let report = cache.prune(u64::MAX);

    assert_eq!(report.removed_files, 1, "the far-future tmp is reclaimed");
    assert!(!future_tmp.exists(), "the far-future tmp is gone");
}

#[test]
fn prune_keeps_tmp_with_mtime_slightly_in_the_future() {
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().to_path_buf());
    let future_tmp = dir.path().join(".tmpnear-future");
    std::fs::write(&future_tmp, b"write with minor clock skew").unwrap();
    set_mtime(
        &future_tmp,
        super::fs_clock_now() + std::time::Duration::from_secs(10),
    );

    let report = cache.prune(0);

    assert_eq!(report.removed_files, 0, "minor clock skew is protected");
    assert!(future_tmp.exists(), "the near-future tmp survives");
}

#[test]
fn prune_reclaims_legacy_png_outside_the_cap() {
    // Legacy `.png` entries are never read under the `.qoi` extension, so prune reclaims
    // every one regardless of the cap; only `.qoi` payload counts against the size cap.
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().to_path_buf());
    cache
        .put_by_key("live", &tiny_decoded_image())
        .expect("seed qoi");
    let legacy = dir.path().join("dead.png");
    std::fs::write(&legacy, encode_png_for_test(&tiny_decoded_image())).unwrap();
    let legacy_bytes = legacy.metadata().unwrap().len();
    // A generous cap that the `.qoi` payload alone fits under.
    let cap = qoi_size(dir.path(), "live");

    let report = cache.prune(cap);

    assert_eq!(report.removed_files, 1, "only the legacy png is reclaimed");
    assert_eq!(report.removed_bytes, legacy_bytes);
    assert_eq!(
        report.retained_bytes, cap,
        "retained total counts the .qoi payload only"
    );
    assert!(!legacy.exists(), "the legacy png is gone");
    assert!(cache.get_by_key("live").is_some(), "the live qoi survives");
}

#[test]
fn clear_reclaims_legacy_png() {
    // `clear` recognizes legacy `.png` as an owned entry and unlinks it
    // alongside current `.qoi` thumbnails.
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().to_path_buf());
    cache
        .put_by_key("live", &tiny_decoded_image())
        .expect("seed qoi");
    let legacy = dir.path().join("dead.png");
    std::fs::write(&legacy, encode_png_for_test(&tiny_decoded_image())).unwrap();
    let expected_bytes = qoi_size(dir.path(), "live") + legacy.metadata().unwrap().len();

    let report = cache.clear();

    assert_eq!(report.removed_files, 2, "both qoi and legacy png cleared");
    assert_eq!(report.removed_bytes, expected_bytes);
    assert!(!legacy.exists(), "the legacy png is gone");
    assert!(cache.get_by_key("live").is_none(), "the qoi is gone");
}

#[test]
fn get_hit_advances_file_mtime() {
    // The near-LRU contract: a HIT refreshes the file's mtime so `prune`'s ascending
    // eviction approximates LRU — a cover read each launch outlives yesterday's orphan.
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().to_path_buf());
    cache
        .put_by_key("aaaa", &tiny_decoded_image())
        .expect("seed");
    let qoi = dir.path().join("aaaa.qoi");
    back_date(&qoi, 1000);
    let before = std::fs::metadata(&qoi).unwrap().modified().unwrap();

    assert!(
        cache.get_by_key("aaaa").is_some(),
        "pre-condition: a cache hit"
    );

    let after = std::fs::metadata(&qoi).unwrap().modified().unwrap();
    assert!(
        after > before,
        "a hit must advance the mtime (touch-on-get)"
    );
}

#[test]
fn get_on_corrupt_file_does_not_touch_mtime() {
    // A corrupt entry must KEEP its old mtime: touching it would push the
    // garbage to the back of the eviction order and keep it alive forever.
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().to_path_buf());
    let qoi = dir.path().join("aaaa.qoi");
    std::fs::write(&qoi, b"this is not a QOI").unwrap();
    back_date(&qoi, 1000);
    let before = std::fs::metadata(&qoi).unwrap().modified().unwrap();

    assert!(
        cache.get_by_key("aaaa").is_none(),
        "pre-condition: a decode failure"
    );

    let after = std::fs::metadata(&qoi).unwrap().modified().unwrap();
    assert_eq!(after, before, "a failed decode must not refresh the mtime");
}

#[test]
fn is_owned_recognizes_write_atomic_temp_name() {
    // `put` writes through `write_atomic`, whose `NamedTempFile` default name is
    // `.tmpXXXXXX` (a `.tmp` PREFIX). The matcher must recognize it so `prune` reclaims it.
    let dir = tempdir().unwrap();
    let tmp = tempfile::NamedTempFile::new_in(dir.path()).expect("create temp in cache dir");
    let name = tmp
        .path()
        .file_name()
        .expect("temp file has a name")
        .to_owned();
    assert!(
        super::is_owned_cache_file_name(&name),
        "prune must recognize a write_atomic temp ({name:?}) as reclaimable"
    );
}

#[test]
fn put_get_roundtrip_preserves_multicolor_pixels() {
    let dir = tempdir().unwrap();
    let cache = FsThumbStore::with_dir(dir.path().to_path_buf());

    // 4x4 image whose pixels carry distinct RGBA values (from the pixel index), so a
    // channel-swap or row-stride bug can't round-trip unnoticed (a solid fixture would).
    let mut rgba = Vec::with_capacity(4 * 4 * 4);
    for i in 0..(4u8 * 4) {
        rgba.extend_from_slice(&[i, i.wrapping_add(64), i.wrapping_add(128), 255]);
    }
    let original = DecodedImage::new(rgba, 4, 4).expect("valid 4x4 RGBA");

    cache
        .put_by_key("multicolor_key", &original)
        .expect("put must succeed");
    let retrieved = cache
        .get_by_key("multicolor_key")
        .expect("get must return Some");
    assert_eq!(retrieved.width(), original.width());
    assert_eq!(retrieved.height(), original.height());
    assert_eq!(
        retrieved.rgba(),
        original.rgba(),
        "multi-color RGBA must round-trip byte-exact"
    );
}
