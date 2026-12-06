//! Removal shared by open-time rejection and cover-time detection of empty books.

use std::cell::RefCell;
use std::path::Path;

use gashuu_core::{BookId, CoreError, Library, ThumbStore};

use crate::cover_loader::purge_thumbnails;

/// Result of [`remove_empty_book`]: the removed book's display title (captured
/// BEFORE removal), whether the book was actually present (and thus removed),
/// and the pre-captured (untranslated) library-save error — `None` when nothing
/// was removed (no save attempted) or the save succeeded.
pub(crate) struct EmptyBookOutcome {
    pub(crate) title: String,
    pub(crate) removed: bool,
    pub(crate) save_error: Option<String>,
}

/// The single home of the empty-book removal transaction: capture the display
/// title (stored `Book::title` preferred, `gashuu_core::display_title` fallback
/// when the book was never added) → `Library::remove` (idempotent) → save (only
/// when something was removed) → best-effort thumbnail purge. Both the open-time
/// bail-out and the cover-load signal handler call this; callers compose
/// notices / rebuild the carousel from the returned data.
pub(crate) fn remove_empty_book(
    library: &RefCell<Library>,
    id: &BookId,
    fallback: Option<String>,
    thumbs: &dyn ThumbStore,
    importer: Option<&dyn crate::backend::BookImporter>,
    save: impl FnOnce(&Library) -> Result<(), CoreError>,
) -> EmptyBookOutcome {
    // The `borrow_mut` is confined to this statement and drops at the `;`.
    let removal = remove_empty_book_with(&mut library.borrow_mut(), id, fallback, save);
    if removal.removed {
        purge_thumbnails(thumbs, id);
        if let Some(importer) = importer {
            importer.discard(id);
        }
    }
    removal
}

/// Effect-seam twin of [`remove_empty_book`] (same shape as
/// `remove_books_with_rollback`): the save is injected so the transaction's
/// decisions — title preference, save-only-when-removed, error pre-capture —
/// are unit-testable without disk I/O or a cover cache. Unlike that twin it
/// deliberately does NOT roll back on a save failure: an empty book is
/// invalid-by-definition (ADR-0009), so the in-memory removal stands and only
/// the error is reported.
fn remove_empty_book_with(
    lib: &mut Library,
    id: &BookId,
    fallback: Option<String>,
    save: impl FnOnce(&Library) -> Result<(), CoreError>,
) -> EmptyBookOutcome {
    // Prefer the stored Book's title; fall back to the core path-derivation
    // when the book was never added. Captured BEFORE removal.
    let title = lib
        .book(id)
        .map(|book| book.title().to_owned())
        .or(fallback)
        .unwrap_or_else(|| gashuu_core::display_title(Path::new(id.as_str()), false));
    // `Library::remove` is idempotent and returns false when the book is
    // absent; it also clears `last_opened` when it pointed at this book.
    let removed = lib.remove(id);
    // Persist only when something was actually removed; otherwise the shelf
    // is unchanged so there is nothing to save.
    let save_error = if removed {
        match save(lib) {
            Ok(()) => None,
            Err(e) => {
                tracing::error!(error = %e, "failed to save library after removing empty book");
                Some(format!("{e}"))
            }
        }
    } else {
        None
    };
    EmptyBookOutcome {
        title,
        removed,
        save_error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book_path;

    #[test]
    fn remove_empty_book_purges_only_the_removed_book() {
        use crate::recording_thumb_store::{Call, RecordingThumbStore};
        let store = RecordingThumbStore::default();
        let id = BookId::new("/manga/empty.cbz");
        let library = RefCell::new(Library::new());
        library.borrow_mut().add(id.clone(), "Empty".into());

        let importer = crate::backend::fake::FakeBackend::new();
        for _ in 0..2 {
            remove_empty_book(&library, &id, None, &store, Some(importer.as_ref()), |_| {
                Ok(())
            });
        }
        assert_eq!(
            importer.calls(),
            [crate::backend::fake::Call::Discard(id.clone())]
        );
        assert_eq!(store.take_calls(), [Call::PurgeBook(id)]);
    }

    #[test]
    fn remove_empty_book_removes_saves_and_reports_stored_title() {
        let mut lib = Library::new();
        let path = BookId::new("/manga/Empty Vol.cbz");
        lib.add(path.clone(), "Empty Vol".into());
        let saves = std::cell::Cell::new(0);
        let removal = remove_empty_book_with(&mut lib, &path, None, |_| {
            saves.set(saves.get() + 1);
            Ok(())
        });
        assert!(removal.removed);
        assert_eq!(removal.title, "Empty Vol", "stored title preferred");
        assert_eq!(removal.save_error, None);
        assert_eq!(saves.get(), 1, "removal must persist exactly once");
        assert!(lib.books().is_empty());
    }

    #[test]
    fn remove_empty_book_absent_book_skips_save_and_derives_title() {
        let mut lib = Library::new();
        let path = BookId::new("/manga/Never Added.cbz");
        let removal = remove_empty_book_with(&mut lib, &path, None, |_| -> Result<(), CoreError> {
            panic!("save must not be attempted when nothing was removed")
        });
        assert!(!removal.removed);
        assert_eq!(removal.save_error, None);
        assert_eq!(
            removal.title,
            gashuu_core::display_title(&book_path::locate(&path), false),
            "fallback is the core derivation"
        );
    }

    #[test]
    fn remove_empty_book_captures_save_error_and_keeps_removal() {
        let mut lib = Library::new();
        let path = BookId::new("/manga/Empty.cbz");
        lib.add(path.clone(), "Empty".into());
        let removal = remove_empty_book_with(&mut lib, &path, None, |_| Err(CoreError::NoDataDir));
        assert!(
            removal.removed,
            "the in-memory removal stands on save failure"
        );
        let detail = removal.save_error.expect("failure must be pre-captured");
        assert!(!detail.is_empty());
    }
}
