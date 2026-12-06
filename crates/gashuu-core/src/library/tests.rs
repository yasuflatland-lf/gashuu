use super::*;
use crate::view_modes::{CoverMode, FitMode, ReadingDirection, SpreadMode};
use proptest::prelude::*;

#[derive(Debug)]
struct ShelfBook {
    dir: &'static str,
    title: &'static str,
    resume: usize,
    remaining: usize,
    overrides: ViewOverride,
    remove: bool,
}

fn shelf_books() -> impl Strategy<Value = Vec<ShelfBook>> {
    let book = (
        prop::sample::select(vec!["A", "A 2", "b"]),
        prop::sample::select(vec!["Vol 1", "Vol 2", "Vol 10"]),
        1usize..40,
        1usize..40,
        prop::option::of(prop::sample::select(vec![
            ReadingDirection::Ltr,
            ReadingDirection::Rtl,
        ])),
        prop::option::of(prop::sample::select(vec![
            SpreadMode::Single,
            SpreadMode::Double,
            SpreadMode::Auto,
        ])),
        prop::option::of(prop::sample::select(vec![
            CoverMode::Standalone,
            CoverMode::Paired,
        ])),
        prop::sample::select(vec![FitMode::Whole, FitMode::Width, FitMode::Actual]),
        any::<bool>(),
    )
        .prop_map(
            |(
                dir,
                title,
                resume,
                remaining,
                reading_direction,
                spread_mode,
                cover_mode,
                fit_mode,
                remove,
            )| {
                ShelfBook {
                    dir,
                    title,
                    resume,
                    remaining,
                    overrides: ViewOverride {
                        reading_direction,
                        spread_mode,
                        cover_mode,
                        fit_mode: Some(fit_mode),
                    },
                    remove,
                }
            },
        );
    prop::collection::vec(book, 1..=8)
}

// A bookmark is present in most cases, and can point to any generated book.
fn last_opened_index() -> impl Strategy<Value = Option<usize>> {
    prop_oneof![1 => Just(None), 4 => (0usize..8).prop_map(Some)]
}

fn populated_library(
    root: &str,
    books: &[ShelfBook],
    bookmark: Option<usize>,
) -> (Library, Vec<BookId>) {
    let mut lib = Library::new();
    let mut ids = Vec::new();
    for (n, book) in books.iter().enumerate() {
        let id = BookId::new(format!("{root}/{}/{n}.cbz", book.dir));
        assert!(lib.add(id.clone(), book.title.to_owned()).is_some());
        assert!(lib.set_page_count(&id, PageCount::new(book.resume + book.remaining).unwrap()));
        assert!(lib.set_resume_page(&id, book.resume));
        assert!(lib.set_overrides(&id, book.overrides));
        ids.push(id);
    }
    if let Some(index) = bookmark {
        let index = index % books.len();
        lib.register_opened(&ids[index], books[index].title, None);
    }
    (lib, ids)
}

// The store tests share the same generated shelf data as the restore tests.
#[cfg(not(target_arch = "wasm32"))]
impl Library {
    pub(crate) fn shelves_for_persistence_tests() -> impl Strategy<Value = Self> {
        // Loading recanonicalizes existing paths, so use a nonexistent shelf root.
        (shelf_books(), last_opened_index()).prop_map(|(books, bookmark)| {
            populated_library("/gashuu-pbt-absent", &books, bookmark).0
        })
    }
}

// --- display_title tests (the pure title rule) ---

#[test]
fn display_title_uses_dir_name_for_real_folder() {
    // A real existing folder: the rule takes the directory name, not the stem
    // (which would strip a dotted suffix).
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Series.1997");
    std::fs::create_dir(&folder).unwrap();
    assert_eq!(display_title(&folder, true), "Series.1997");
}

#[test]
fn display_title_uses_file_stem_for_archive_path() {
    // A file path (non-directory): the rule takes the file stem, dropping the
    // extension.
    assert_eq!(
        display_title(Path::new("/manga/Cool Title.cbz"), false),
        "Cool Title"
    );
}

#[test]
fn display_title_keeps_leading_dot_name_as_stem() {
    // A dotfile like `.cbz` keeps the whole `.cbz` as its (non-empty) stem, so the
    // empty filter never fires and the title is the dotfile name, not the fallback.
    assert_eq!(display_title(Path::new("/manga/.cbz"), false), ".cbz");
}

#[test]
fn display_title_falls_back_to_lossy_path_when_no_file_component() {
    // A non-dir path whose `file_stem` is None (a trailing `..`) hits the fallback
    // arm: the lossy full path string is used so the title is never empty.
    let title = display_title(Path::new("/manga/.."), false);
    assert!(!title.is_empty());
    assert_eq!(title, "/manga/..");
}

#[test]
fn display_title_falls_back_to_lossy_path_for_root() {
    // A root-ish path has no file_name / file_stem at all, so the rule falls
    // back to the lossy full path string.
    let title = display_title(Path::new("/"), false);
    assert!(!title.is_empty());
    assert_eq!(title, "/");
}

fn add(lib: &mut Library, raw: &str) -> BookId {
    lib.add(BookId::new(raw), display_title(Path::new(raw), false))
        .unwrap()
        .clone()
}

fn title(id: &BookId) -> String {
    display_title(Path::new(id.as_str()), false)
}

#[test]
fn remove_many_report_order_matches_path_order() {
    let mut lib = Library::new();
    let spaced = add(&mut lib, "/m/A 2.cbz");
    let nested = add(&mut lib, "/m/A/1.cbz");
    let report = lib.remove_many(&[spaced.clone(), nested.clone()]);
    assert_eq!(report.removed, vec![nested, spaced]);
}

#[test]
fn register_opened_uses_caller_title_for_a_new_book_and_keeps_stored_title_on_reopen() {
    let mut lib = Library::new();
    let id = BookId::new("opaque-id");
    lib.register_opened(&id, "First title", None);
    assert_eq!(lib.book(&id).unwrap().title(), "First title");
    lib.register_opened(&id, "Changed title", None);
    assert_eq!(lib.book(&id).unwrap().title(), "First title");
}

#[test]
fn canonical_identity_returns_the_canonical_path_for_a_real_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.cbz");
    std::fs::write(&path, b"").unwrap();

    assert_eq!(canonical_identity(&path), path.canonicalize().unwrap());
}

#[test]
fn canonical_identity_falls_back_for_a_missing_path() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("missing.cbz");

    assert_eq!(canonical_identity(&path), path);
}

#[cfg(unix)]
fn utf8_symlink_to_non_utf8_target() -> (tempfile::TempDir, PathBuf) {
    // Unix permits arbitrary path bytes and symlinks, which are needed to
    // reproduce a UTF-8 user selection resolving to a non-UTF-8 identity.
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::symlink;

    let dir = tempfile::tempdir().unwrap();
    let non_utf8_dir = dir.path().join(OsStr::from_bytes(b"bad\xffdir"));
    std::fs::create_dir(&non_utf8_dir).unwrap();
    let target = non_utf8_dir.join("book.cbz");
    std::fs::write(&target, b"").unwrap();
    let link = dir.path().join("book-link.cbz");
    symlink(target, &link).unwrap();
    (dir, link)
}

#[cfg(unix)]
#[cfg_attr(
    target_os = "macos",
    ignore = "macOS file systems reject non-UTF-8 file names"
)]
#[test]
fn canonical_identity_falls_back_when_the_canonical_form_is_not_utf8() {
    let (_dir, link) = utf8_symlink_to_non_utf8_target();

    assert_eq!(canonical_identity(&link), link);
}

#[cfg(unix)]
#[cfg_attr(
    target_os = "macos",
    ignore = "macOS file systems reject non-UTF-8 file names"
)]
#[test]
fn a_library_built_through_canonical_identity_always_serializes() {
    let (_dir, link) = utf8_symlink_to_non_utf8_target();
    let mut lib = Library::new();

    assert!(lib
        .add(
            BookId::from_canonical_path(&canonical_identity(&link)).unwrap(),
            display_title(&link, false)
        )
        .is_some());
    let value: serde_json::Value =
        serde_json::from_str(&lib.to_json().expect("UTF-8 identity must serialize")).unwrap();

    assert_eq!(value["books"][0]["path"].as_str(), link.to_str());
}

#[test]
fn a_new_library_and_a_newly_added_book_start_empty() {
    let mut library = Library::new();
    let absent = BookId::new("/manga/missing.cbz");
    assert!(library.books().is_empty());
    assert_eq!(library.last_opened(), None);
    assert!(library.book(&absent).is_none());
    assert!(library.overrides_for(&absent).is_empty());

    let id = BookId::new("/manga/a.cbz");
    assert!(library.add(id.clone(), "a".into()).is_some());
    let book = library.book(&id).unwrap();
    assert_eq!(book.id(), &id);
    assert_eq!(book.progress().total(), None);
    assert_eq!(book.progress(), ReadingProgress::default());
    assert!(book.overrides().is_empty());
    assert_eq!(library.last_opened(), None);
}

#[test]
fn add_tie_breaks_same_title_by_canonical_path() {
    let dir = tempfile::tempdir().unwrap();
    let a_dir = dir.path().join("a");
    let b_dir = dir.path().join("b");
    std::fs::create_dir(&a_dir).unwrap();
    std::fs::create_dir(&b_dir).unwrap();
    let a = a_dir.join("Same.cbz");
    let b = b_dir.join("Same.cbz");
    std::fs::write(&a, []).unwrap();
    std::fs::write(&b, []).unwrap();
    let a = BookId::from_canonical_path(&a.canonicalize().unwrap()).unwrap();
    let b = BookId::from_canonical_path(&b.canonicalize().unwrap()).unwrap();

    let mut lib = Library::new();
    assert!(lib.add(b.clone(), title(&b)).is_some());
    assert!(lib.add(a.clone(), title(&a)).is_some());

    let paths: Vec<&BookId> = lib.books().iter().map(|book| book.id()).collect();
    assert_eq!(paths, vec![&a, &b]);
}

#[test]
fn add_returns_stored_canonical_path_then_none_on_duplicate() {
    // A real temp file whose identity is produced caller-side; the first add
    // returns that canonical path and the second (duplicate) is None.
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Book.cbz");
    std::fs::write(&file, []).unwrap();
    let canonical = BookId::from_canonical_path(&file.canonicalize().unwrap()).unwrap();

    let mut lib = Library::new();
    assert_eq!(
        lib.add(
            BookId::from_canonical_path(&canonical_identity(&file)).unwrap(),
            display_title(&file, false)
        ),
        Some(&canonical),
        "first add must return the stored canonical path"
    );
    assert!(
        lib.add(
            BookId::from_canonical_path(&canonical_identity(&file)).unwrap(),
            display_title(&file, false)
        )
        .is_none(),
        "adding the same path again must return None (duplicate)"
    );
    assert_eq!(lib.books().len(), 1);
}

#[test]
fn add_stores_caller_supplied_canonical_identity() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Series.1997");
    std::fs::create_dir(&folder).unwrap();
    let canonical = BookId::from_canonical_path(&canonical_identity(&folder.join("."))).unwrap();

    let mut lib = Library::new();
    assert!(lib
        .add(canonical.clone(), display_title(&folder, true))
        .is_some());
    assert_eq!(lib.books().len(), 1);
    assert_eq!(lib.books()[0].id(), &canonical);
    assert_eq!(lib.books()[0].title(), "Series.1997");
}

#[test]
fn add_stores_the_given_identity_verbatim() {
    // The aggregate no longer canonicalises: whatever identity the caller
    // supplies is what gets stored, even when the filesystem could resolve it
    // to something shorter.
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Series.1997");
    std::fs::create_dir(&folder).unwrap();
    // Existing, resolvable, but deliberately NOT canonical.
    let non_canonical = dir
        .path()
        .join("..")
        .join(dir.path().file_name().expect("tempdir has a leaf name"));
    let non_canonical = non_canonical.join("Series.1997");
    assert_ne!(
        non_canonical,
        non_canonical.canonicalize().unwrap(),
        "the fixture must be genuinely non-canonical"
    );

    let mut lib = Library::new();
    assert!(lib
        .add(
            BookId::from_canonical_path(&non_canonical).unwrap(),
            display_title(&non_canonical, true)
        )
        .is_some());
    assert_eq!(lib.books().len(), 1);
    assert_eq!(
        lib.books()[0].id(),
        &BookId::from_canonical_path(&non_canonical).unwrap(),
        "add must store the caller-supplied identity verbatim"
    );
}

#[test]
fn restore_drops_a_stale_bookmark_not_on_the_shelf() {
    // The membership guard (invariant S69): a last_opened that points at no
    // shelved book must be dropped, never re-installed as a dangling bookmark.
    let mut lib = Library::new();
    let a = BookId::new("/manga/a.cbz");
    assert!(lib.add(a.clone(), title(&a)).is_some());
    let removed: Vec<Book> = lib.books().to_vec();
    assert_eq!(lib.remove_many(std::slice::from_ref(&a)).removed.len(), 1);

    // Restore the book but point the bookmark at a book that was never re-inserted.
    lib.restore(removed, Some(BookId::new("/manga/ghost.cbz")));
    assert_eq!(lib.books().len(), 1, "the removed book is back");
    assert_eq!(
        lib.last_opened(),
        None,
        "a bookmark absent from the shelf must not be installed"
    );
}

#[test]
fn set_page_count_keeps_a_stale_resume_page() {
    let mut lib = Library::new();
    let path = BookId::new("/manga/a.cbz");
    assert!(lib.add(path.clone(), title(&path)).is_some());
    assert!(lib.set_resume_page(&path, 40));
    assert!(
        lib.set_page_count(&path, PageCount::new(5).unwrap()),
        "the count write changed something, so the caller must save"
    );
    let progress = lib.book(&path).unwrap().progress();
    assert_eq!(progress.last_viewed(), 4);
    assert_eq!(progress.current(), 5);
    assert_eq!(progress.recorded(), 40);
}

#[test]
fn stale_pair_in_json_reads_clamped_and_saves_verbatim() {
    let json = r#"{"path":"a.cbz","title":"a","last_page":40,"page_count":5}"#;
    let book: Book = serde_json::from_str(json).unwrap();
    assert_eq!(book.progress().last_viewed(), 4);
    assert_eq!(serde_json::to_value(book).unwrap()["last_page"], 40);
}

#[test]
fn book_record_page_count_round_trips_unchanged() {
    for count in [0, 12] {
        let fixture = format!(
            r#"{{
  "version": 1,
  "books": [
    {{
      "path": "/m/a.cbz",
      "title": "a",
      "last_page": 3,
      "page_count": {count}
    }}
  ]
}}"#
        );
        let lib = Library::from_json(&fixture).unwrap();
        assert_eq!(lib.books()[0].progress().total(), PageCount::new(count));
        assert_eq!(lib.to_json().unwrap(), fixture);
    }
}

#[test]
fn book_json_shape_is_byte_identical() {
    let mut lib = Library::new();
    let path = BookId::new("a.cbz");
    assert!(lib.add(path.clone(), title(&path)).is_some());
    assert!(lib.set_resume_page(&path, 3));
    let unknown = r#"{
  "version": 1,
  "books": [
    {
      "path": "a.cbz",
      "title": "a",
      "last_page": 3,
      "page_count": 0
    }
  ]
}"#;
    assert_eq!(lib.to_json().unwrap(), unknown);
    assert!(lib.set_page_count(&path, PageCount::new(10).unwrap()));
    let known = unknown.replace(r#""page_count": 0"#, r#""page_count": 10"#);
    assert_eq!(lib.to_json().unwrap(), known);
}

#[test]
fn book_without_page_count_field_deserializes_to_unknown() {
    // Backward compat: an older `Book` JSON predating the `page_count` field must
    // still deserialize, the missing field defaulting to unknown (`None`).
    let value = serde_json::json!({
        "path": "/manga/a.cbz",
        "title": "a",
        "last_page": 5,
    });
    let book: Book = serde_json::from_value(value).unwrap();
    assert_eq!(book.id(), &BookId::new("/manga/a.cbz"));
    assert_eq!(book.progress().last_viewed(), 5);
    assert_eq!(book.progress().total(), None);
}

#[test]
fn transient_smaller_page_count_does_not_lower_resume() {
    let mut lib = Library::new();
    let id = BookId::new("/manga/a.cbz");
    lib.register_opened(&id, "A", PageCount::new(10));
    assert!(lib.set_resume_page(&id, 8));

    let shortened = lib.register_opened(&id, "A", PageCount::new(5));
    assert_eq!(shortened.resume.last_viewed(), 4);
    assert!(!lib.set_resume_page(&id, 4));

    let restored = lib.register_opened(&id, "A", PageCount::new(10));
    assert_eq!(restored.resume.last_viewed(), 8);
}

// --- last_opened tests ---

#[test]
fn last_opened_is_shelved_after_every_public_mutation() {
    let assert_shelved = |lib: &Library| {
        assert!(lib.last_opened().is_none_or(|id| lib.book(id).is_some()));
    };
    let mut lib = Library::new();
    let a = BookId::new("/m/a.cbz");
    lib.register_opened(&a, "a", None);
    assert_shelved(&lib);
    let book_a = lib.book(&a).unwrap().clone();
    lib.remove(&a);
    assert_shelved(&lib);
    lib.restore(vec![book_a], Some(a.clone()));
    assert_shelved(&lib);
    lib.remove_many(&[a]);
    assert_shelved(&lib);
    lib.clear();
    assert_shelved(&lib);
}

fn library_with_exact_duplicate_ids() -> Library {
    Library::from_parts(
        serde_json::from_value::<Vec<Book>>(serde_json::json!([
            {"path": "books/u1/a.cbz", "title": "Original", "last_page": 3},
            {"path": "books/u1/a.cbz", "title": "Duplicate", "last_page": 7,
             "page_count": 20, "overrides": {"reading_direction": "rtl"}}
        ]))
        .unwrap(),
        None,
    )
}

#[test]
fn normalize_merges_exact_duplicate_ids() {
    let mut lib = library_with_exact_duplicate_ids();

    lib.normalize();

    assert_eq!(lib.books().len(), 1);
    let book = lib.book(&BookId::new("books/u1/a.cbz")).unwrap();
    assert_eq!(book.title(), "Original");
    assert_eq!(book.progress().last_viewed(), 7);
    assert_eq!(book.progress().total(), PageCount::new(20));
    assert_eq!(
        book.overrides(),
        ViewOverride {
            reading_direction: Some(crate::view_modes::ReadingDirection::Rtl),
            ..ViewOverride::none()
        }
    );
}

#[test]
fn duplicate_merge_does_not_invent_progress() {
    let json = r#"{"version":1,"books":[
        {"path":"/nonexistent/formal/a.cbz","title":"a","last_page":0,"page_count":10},
        {"path":"/nonexistent/formal/a.cbz","title":"a","last_page":50,"page_count":0}
    ]}"#;
    let lib = Library::from_json(json).unwrap();

    assert_eq!(lib.books().len(), 1);
    let progress = lib.books()[0].progress();
    assert_eq!(progress.last_viewed(), 0);
    assert_eq!(progress.total(), PageCount::new(10));
    assert_eq!(progress.fraction(), 0.0);
}

#[test]
fn duplicate_merge_keeps_position_and_total_from_one_member() {
    let json = r#"{"version":1,"books":[
        {"path":"/nonexistent/formal/a.cbz","title":"a","last_page":3,"page_count":10},
        {"path":"/nonexistent/formal/a.cbz","title":"a","last_page":7,"page_count":20}
    ]}"#;
    let lib = Library::from_json(json).unwrap();

    assert_eq!(lib.books().len(), 1);
    let progress = lib.books()[0].progress();
    assert_eq!(progress.last_viewed(), 7);
    assert_eq!(progress.total(), PageCount::new(20));
    assert_eq!(progress.fraction(), 7.0 / 19.0);
}

#[test]
fn normalize_dedup_keeps_set_resume_page_on_the_only_copy() {
    let mut lib = library_with_exact_duplicate_ids();
    lib.normalize();
    let id = BookId::new("books/u1/a.cbz");

    assert!(lib.set_resume_page(&id, 5));
    assert_eq!(lib.book(&id).unwrap().progress().last_viewed(), 5);
    assert_eq!(lib.books().len(), 1);
}

#[test]
fn normalize_clears_orphan_last_opened() {
    // Build a library via serde with a last_opened that points at a path
    // NOT present in books, then confirm normalize() resets it to None.
    let json = serde_json::json!({
        "version": 1,
        "books": [{"path": "/manga/a.cbz", "title": "a", "last_page": 0, "page_count": 0}],
        "last_opened": "/manga/gone.cbz"
    })
    .to_string();
    let lib = Library::from_json(&json).unwrap();
    assert_eq!(
        lib.last_opened(),
        None,
        "normalize must clear an orphan last_opened"
    );
}

#[test]
fn normalize_keeps_valid_last_opened() {
    // A valid last_opened (path is in books) must survive normalize().
    let json = serde_json::json!({
        "version": 1,
        "books": [{"path": "/manga/a.cbz", "title": "a", "last_page": 0, "page_count": 0}],
        "last_opened": "/manga/a.cbz"
    })
    .to_string();
    let lib = Library::from_json(&json).unwrap();
    assert_eq!(
        lib.last_opened(),
        Some(&BookId::new("/manga/a.cbz")),
        "normalize must keep a valid last_opened"
    );
}

// recanonicalize_and_merge tests: each builds a `library.json` with path spellings
// crafted directly (bypassing add-time canonicalization) so two entries name one file.

/// Build a non-canonical spelling of `canonical` by routing through a `..`
/// detour (`<dir>/sub/../<name>`), creating the `sub` directory so the path
/// resolves. A `..` component is NOT folded away by `Path` comparison (unlike
/// `.`), so the result is genuinely distinct from `canonical` AND canonicalizes
/// back to it — faithfully reproducing the divergent-spelling bug (a plain `.`
/// segment would compare equal and the add-time dedup would already catch it).
fn detour_spelling(canonical: &Path) -> PathBuf {
    let parent = canonical.parent().unwrap();
    let sub = parent.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    sub.join("..").join(canonical.file_name().unwrap())
}

#[test]
fn recanonicalize_merges_two_spellings_of_same_file() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Book.cbz");
    std::fs::write(&file, []).unwrap();
    let canonical = file.canonicalize().unwrap();
    let non_canonical = detour_spelling(&canonical);
    assert_ne!(
        canonical, non_canonical,
        "the two spellings must differ as strings"
    );

    // Two entries naming the SAME file, fields set so the merge policy is non-vacuous:
    // Progress comes from member[1], while overrides and title come from member[0].
    let json = serde_json::json!({
        "version": 1,
        "books": [
            {"path": canonical.to_str().unwrap(), "title": "Book", "last_page": 3,
             "page_count": 0, "overrides": {"reading_direction": "rtl"}},
            {"path": non_canonical.to_str().unwrap(), "title": "Other", "last_page": 7,
             "page_count": 20},
        ]
    })
    .to_string();

    let lib = Library::from_json(&json).unwrap();

    assert_eq!(
        lib.books().len(),
        1,
        "two spellings of one file merge into a single book"
    );
    let book = &lib.books()[0];
    assert_eq!(
        book.id(),
        &BookId::from_canonical_path(&canonical).unwrap(),
        "survivor path is the canonical key"
    );
    assert_eq!(
        book.progress().last_viewed(),
        7,
        "resume comes from the member with a known total"
    );
    assert_eq!(
        book.progress().total(),
        PageCount::new(20),
        "count comes from the same member as the resume"
    );
    assert_eq!(
        book.title(),
        "Book",
        "title is the first member's title (earliest-added identity)"
    );
    assert_eq!(
        book.overrides().reading_direction,
        Some(crate::view_modes::ReadingDirection::Rtl),
        "overrides come from the first non-empty member"
    );
}

#[test]
fn merge_group_prefers_the_member_with_a_known_total() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Book.cbz");
    std::fs::write(&file, []).unwrap();
    let canonical = file.canonicalize().unwrap();
    let non_canonical = detour_spelling(&canonical);

    let json = serde_json::json!({
        "version": 1,
        "books": [
            {"path": canonical.to_str().unwrap(), "title": "Book", "last_page": 0,
             "page_count": 5},
            {"path": non_canonical.to_str().unwrap(), "title": "Other", "last_page": 40,
             "page_count": 0},
        ]
    })
    .to_string();

    let lib = Library::from_json(&json).unwrap();

    assert_eq!(lib.books().len(), 1, "the two spellings merge");
    let book = &lib.books()[0];
    assert_eq!(book.progress(), ReadingProgress::new(0, PageCount::new(5)));
}

#[test]
fn recanonicalize_upgrades_single_noncanonical_path() {
    // A lone entry whose stored path is non-canonical but now resolves must
    // have its path upgraded to canonical on load (group size 1, no merge).
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Book.cbz");
    std::fs::write(&file, []).unwrap();
    let canonical = file.canonicalize().unwrap();
    let non_canonical = detour_spelling(&canonical);

    let json = serde_json::json!({
        "version": 1,
        "books": [
            {"path": non_canonical.to_str().unwrap(), "title": "Book", "last_page": 5,
             "page_count": 0},
        ]
    })
    .to_string();

    let lib = Library::from_json(&json).unwrap();

    assert_eq!(lib.books().len(), 1);
    assert_eq!(
        lib.books()[0].id(),
        &BookId::from_canonical_path(&canonical).unwrap(),
        "a resolvable non-canonical path is upgraded to canonical on load"
    );
    assert_eq!(
        lib.books()[0].progress().last_viewed(),
        5,
        "the book's data survives the upgrade"
    );
}

#[test]
fn recanonicalize_preserves_missing_path_unchanged() {
    // A path that does not resolve (canonicalize fails) must be kept verbatim —
    // neither dropped nor merged. Regression guard for the missing-file case.
    let raw = "/manga/definitely/missing/Book.cbz";
    let json = serde_json::json!({
        "version": 1,
        "books": [
            {"path": raw, "title": "Book", "last_page": 9, "page_count": 0},
        ]
    })
    .to_string();

    let lib = Library::from_json(&json).unwrap();

    assert_eq!(lib.books().len(), 1, "a missing-path book is kept");
    assert_eq!(
        lib.books()[0].id(),
        &BookId::new(raw),
        "the raw path is preserved unchanged"
    );
    assert_eq!(lib.books()[0].progress().last_viewed(), 9);
}

#[test]
fn recanonicalize_repoints_last_opened_to_survivor() {
    // last_opened spelled as the merged-away path must be repointed to the surviving
    // canonical path; without the repoint, normalize's orphan-clear would reset it to None.
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Book.cbz");
    std::fs::write(&file, []).unwrap();
    let canonical = file.canonicalize().unwrap();
    let non_canonical = detour_spelling(&canonical);

    let json = serde_json::json!({
        "version": 1,
        "books": [
            {"path": canonical.to_str().unwrap(), "title": "Book", "last_page": 0,
             "page_count": 0},
            {"path": non_canonical.to_str().unwrap(), "title": "Book", "last_page": 0,
             "page_count": 0},
        ],
        "last_opened": non_canonical.to_str().unwrap(),
    })
    .to_string();

    let lib = Library::from_json(&json).unwrap();

    assert_eq!(
        lib.books().len(),
        1,
        "the duplicate spelling is merged away"
    );
    assert_eq!(
        lib.last_opened(),
        Some(&BookId::from_canonical_path(&canonical).unwrap()),
        "last_opened is repointed to the surviving canonical path"
    );
}

#[test]
fn recanonicalize_keeps_books_in_natural_order() {
    // After re-canonicalization/merge the shelf must still obey book_order. Missing
    // paths are kept verbatim, so this also confirms the sort runs over survivors.
    let json = serde_json::json!({
        "version": 1,
        "books": [
            {"path": "/manga/vol 10.cbz", "title": "vol 10", "last_page": 0, "page_count": 0},
            {"path": "/manga/vol 1.cbz", "title": "vol 1", "last_page": 0, "page_count": 0},
            {"path": "/manga/vol 2.cbz", "title": "vol 2", "last_page": 0, "page_count": 0},
        ]
    })
    .to_string();

    let lib = Library::from_json(&json).unwrap();

    let titles: Vec<&str> = lib.books().iter().map(|b| b.title()).collect();
    assert_eq!(
        titles,
        vec!["vol 1", "vol 2", "vol 10"],
        "post-merge books obey natural title order"
    );
}

#[test]
fn title_for_prefers_the_stored_title() {
    let mut library = Library::default();
    let id = BookId::new("/m/a.cbz");
    library.add(id.clone(), "Custom".into());
    assert_eq!(library.title_for(&id, false), "Custom");
    assert_eq!(
        library.title_for(&BookId::new("/m/Other Vol.cbz"), false),
        "Other Vol"
    );
}

#[test]
fn register_opened_adds_a_fresh_book_in_shelf_order() {
    let mut library = Library::new();
    for (id, title) in [
        ("/m/c.cbz", "Vol 10"),
        ("/m/b.cbz", "Vol 2"),
        ("/m/a.cbz", "Vol 1"),
    ] {
        library.register_opened(&BookId::new(id), title, None);
    }
    let titles: Vec<_> = library.books().iter().map(Book::title).collect();
    assert_eq!(titles, ["Vol 1", "Vol 2", "Vol 10"]);
    assert_eq!(library.last_opened(), Some(&BookId::new("/m/a.cbz")));
}

#[test]
fn from_json_ignores_an_orphan_last_opened() {
    let library = Library::from_json(r#"{"version":1,"books":[{"path":"/m/a.cbz","title":"a","last_page":0,"page_count":0}],"last_opened":"/m/gone.cbz"}"#).unwrap();
    assert_eq!(library.last_opened(), None);
}

mod props {
    use super::*;

    #[derive(Debug, Default)]
    struct ModelBook {
        title: &'static str,
        recorded: usize,
        total: Option<usize>,
        overrides: ViewOverride,
    }

    impl ModelBook {
        fn displayed(&self) -> usize {
            self.total
                .map_or(self.recorded, |n| self.recorded.min(n - 1))
        }

        fn check_progress(&self, progress: ReadingProgress) {
            assert_eq!(progress.recorded(), self.recorded);
            assert_eq!(progress.total().map(PageCount::get), self.total);
            assert_eq!(progress.last_viewed(), self.displayed());
            assert_eq!(progress.current(), self.displayed() + 1);
            let fraction = match self.total {
                None => 0.0,
                Some(1) => 1.0,
                Some(n) => self.displayed() as f32 / (n - 1) as f32,
            };
            assert_eq!(progress.fraction(), fraction);
        }
    }

    type Entry = (usize, &'static str);

    #[derive(Debug, Clone)]
    enum Op {
        Add(Entry),
        AddMany(Vec<Entry>),
        Remove(usize),
        RemoveMany(Vec<usize>),
        Register(Entry, Option<usize>),
        Resume(usize, usize),
        Count(usize, usize),
        Overrides(usize, ViewOverride),
        Clear,
        RoundTrip,
    }

    fn operations() -> impl Strategy<Value = Vec<Op>> {
        let entry = (
            0usize..9,
            prop::sample::select(vec![
                "vol 2", "Vol 10", "vol 1", "Vol 01", "", "Ω 3", "vol 2",
            ]),
        );
        let overrides = (
            prop::option::of(prop::sample::select(vec![
                ReadingDirection::Ltr,
                ReadingDirection::Rtl,
            ])),
            prop::option::of(prop::sample::select(vec![
                SpreadMode::Auto,
                SpreadMode::Single,
                SpreadMode::Double,
            ])),
            prop::option::of(prop::sample::select(vec![
                CoverMode::Paired,
                CoverMode::Standalone,
            ])),
            prop::option::of(prop::sample::select(vec![
                FitMode::Width,
                FitMode::Whole,
                FitMode::Actual,
            ])),
        )
            .prop_map(
                |(reading_direction, spread_mode, cover_mode, fit_mode)| ViewOverride {
                    reading_direction,
                    spread_mode,
                    cover_mode,
                    fit_mode,
                },
            );
        let op = prop_oneof![
            entry.clone().prop_map(Op::Add),
            prop::collection::vec(entry.clone(), 0..5).prop_map(Op::AddMany),
            (0usize..9).prop_map(Op::Remove),
            prop::collection::vec(0usize..9, 0..5).prop_map(Op::RemoveMany),
            (entry, prop::option::of(1usize..=50)).prop_map(|(e, n)| Op::Register(e, n)),
            (0usize..9, 0usize..80).prop_map(|(i, n)| Op::Resume(i, n)),
            (0usize..9, 1usize..=50).prop_map(|(i, n)| Op::Count(i, n)),
            (0usize..9, overrides).prop_map(|(i, v)| Op::Overrides(i, v)),
            Just(Op::Clear),
            Just(Op::RoundTrip),
        ];
        prop::collection::vec(op, 0..40)
    }

    #[derive(Default)]
    struct Shelf {
        books: Vec<(BookId, ModelBook)>,
        last_opened: Option<BookId>,
    }

    impl Shelf {
        fn book(&mut self, id: &BookId) -> Option<&mut ModelBook> {
            self.books
                .iter_mut()
                .find(|(key, _)| key == id)
                .map(|(_, book)| book)
        }

        fn add(&mut self, id: &BookId, title: &'static str) -> bool {
            if self.book(id).is_some() {
                return false;
            }
            self.books.push((
                id.clone(),
                ModelBook {
                    title,
                    ..Default::default()
                },
            ));
            self.books.sort_by(|(a, left), (b, right)| {
                crate::ordering::natural_cmp(left.title, right.title)
                    .then_with(|| a.as_str().cmp(b.as_str()))
            });
            true
        }

        fn remove(&mut self, id: &BookId) -> bool {
            let Some(index) = self.books.iter().position(|(key, _)| key == id) else {
                return false;
            };
            self.books.remove(index);
            if self.last_opened.as_ref() == Some(id) {
                self.last_opened = None;
            }
            true
        }

        fn check(&self, lib: &Library, ids: &[BookId]) {
            assert_eq!(lib.last_opened(), self.last_opened.as_ref());
            assert_eq!(lib.books().len(), self.books.len());
            for (actual, (id, expected)) in lib.books().iter().zip(&self.books) {
                assert_eq!(actual.id(), id);
                assert_eq!(actual.title(), expected.title);
                expected.check_progress(actual.progress());
            }
            for id in ids {
                let expected = self.books.iter().find(|(key, _)| key == id);
                assert_eq!(lib.book(id).map(Book::id), expected.map(|(key, _)| key));
                assert_eq!(
                    lib.overrides_for(id),
                    expected.map(|(_, b)| b.overrides).unwrap_or_default()
                );
            }
        }

        fn apply(&mut self, op: Op, lib: &mut Library, ids: &[BookId]) {
            match op {
                Op::Add((i, title)) => {
                    assert_eq!(
                        lib.add(ids[i].clone(), title.into()),
                        self.add(&ids[i], title).then_some(&ids[i])
                    );
                }
                Op::AddMany(entries) => {
                    let input = entries
                        .iter()
                        .map(|&(i, title)| (ids[i].clone(), title.into()))
                        .collect();
                    let added: Vec<_> = entries
                        .into_iter()
                        .filter(|&(i, title)| self.add(&ids[i], title))
                        .map(|(i, _)| ids[i].clone())
                        .collect();
                    assert_eq!(lib.add_many(input), added);
                }
                Op::Remove(i) => assert_eq!(lib.remove(&ids[i]), self.remove(&ids[i])),
                Op::RemoveMany(indices) => {
                    let mut input: Vec<_> = indices.into_iter().map(|i| ids[i].clone()).collect();
                    let actual = lib.remove_many(&input);
                    input.sort();
                    input.dedup();
                    let (removed, not_found) = input.into_iter().partition(|id| self.remove(id));
                    assert_eq!(actual, RemovalReport { removed, not_found });
                }
                Op::Register((i, title), count) => {
                    self.add(&ids[i], title);
                    let book = self.book(&ids[i]).unwrap();
                    let changed = count.is_some() && book.total != count;
                    book.total = count.or(book.total);
                    let actual =
                        lib.register_opened(&ids[i], title, count.and_then(PageCount::new));
                    assert_eq!(actual.count_changed, changed);
                    book.check_progress(actual.resume);
                    self.last_opened = Some(ids[i].clone());
                }
                Op::Resume(i, page) => {
                    let changed = self.book(&ids[i]).is_some_and(|book| {
                        let old = book.recorded;
                        if page != book.displayed() {
                            book.recorded = page;
                        }
                        book.recorded != old
                    });
                    assert_eq!(lib.set_resume_page(&ids[i], page), changed);
                }
                Op::Count(i, n) => {
                    let changed = self
                        .book(&ids[i])
                        .is_some_and(|book| book.total.replace(n) != Some(n));
                    assert_eq!(
                        lib.set_page_count(&ids[i], PageCount::new(n).unwrap()),
                        changed
                    );
                }
                Op::Overrides(i, value) => {
                    let changed = self
                        .book(&ids[i])
                        .is_some_and(|book| std::mem::replace(&mut book.overrides, value) != value);
                    assert_eq!(lib.set_overrides(&ids[i], value), changed);
                }
                Op::Clear => {
                    assert_eq!(
                        lib.clear(),
                        !self.books.is_empty() || self.last_opened.is_some()
                    );
                    *self = Self::default();
                }
                Op::RoundTrip => *lib = Library::from_json(&lib.to_json().unwrap()).unwrap(),
            }
        }
    }

    proptest! {
        /// Restoring removed books and their bookmark reproduces the original shelf JSON.
        #[test]
        fn prop_remove_then_restore_reproduces_library_json(books in shelf_books(), bookmark in last_opened_index()) {
            let (mut lib, ids) = populated_library("/m", &books, bookmark);
            let before = lib.to_json().unwrap();
            let last_opened = lib.last_opened().cloned();
            let subset: Vec<_> = ids.into_iter().zip(&books)
                .filter_map(|(id, book)| book.remove.then_some(id))
                .collect();
            let removed = subset.iter().map(|id| lib.book(id).unwrap().clone()).collect();

            let report = lib.remove_many(&subset);
            prop_assert_eq!(report.removed.len(), subset.len());
            for id in &subset {
                prop_assert!(lib.book(id).is_none());
            }
            lib.restore(removed, last_opened);

            prop_assert_eq!(lib.to_json().unwrap(), before);
        }

        /// Restoring an older copy preserves the progress of a book already on the shelf.
        #[test]
        fn prop_restore_does_not_overwrite_newer_progress(
            books in shelf_books(), bookmark in last_opened_index(), index in 0usize..8,
        ) {
            let (mut lib, ids) = populated_library("/m", &books, bookmark);
            let id = &ids[index % ids.len()];
            let stale = lib.book(id).unwrap().clone();
            prop_assert!(lib.set_resume_page(id, stale.progress().last_viewed() - 1));
            let updated = lib.to_json().unwrap();

            lib.restore(vec![stale], None);

            prop_assert_eq!(lib.to_json().unwrap(), updated);
        }
    }

    proptest! {
        /// Each operation reports its effect and leaves the sorted shelf, progress and bookmark equal to the model.
        #[test]
        fn prop_library_matches_reference_model(ops in operations()) {
            let ids: [BookId; 9] = std::array::from_fn(|i| {
                BookId::new(format!("/gashuu-pbt-absent/{}{}.cbz", ["a", "B", "c"][i % 3], i / 3))
            });
            let mut lib = Library::new();
            let mut model = Shelf::default();
            for op in ops {
                model.apply(op, &mut lib, &ids);
                model.check(&lib, &ids);
            }
        }
    }
}
