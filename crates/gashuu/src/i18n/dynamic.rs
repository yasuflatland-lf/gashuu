//! Fluent-backed dynamic message functions.
//!
//! These functions replace the former `messages.rs` exhaustive-match catalog
//! for all runtime-composed strings (status line, notices, error messages).
//! Each function takes a `&FluentLanguageLoader` borrowed from a [`super::Localizer`]
//! and returns a freshly formatted [`String`] in the active locale.
//!
//! The `format_status` and `format_notices` aggregators apply the active locale to
//! the language-free content structs from `crate::viewer_state` (`StatusContent`)
//! and `crate::open_book` (`NoticesContent`) respectively; the remaining functions format
//! individual messages from `gashuu_core` types.

use crate::backend::BackendError;
use crate::open_book::{NoticesContent, SkippedDetail};
use crate::viewer_state::{StatusContent, StatusKind};
use gashuu_core::{ClearCacheReport, ReadingDirection, SpreadMode};
use i18n_embed::fluent::FluentLanguageLoader;
use i18n_embed_fl::fl;
use std::fmt::Display;

// ---- Static no-arg messages -----------------------------------------------

/// Status line when no source has been opened yet.
pub(crate) fn no_folder_opened(loader: &FluentLanguageLoader) -> String {
    fl!(loader, "viewer-no-folder")
}

/// Status line when the opened source contains no displayable images.
pub(crate) fn no_images(loader: &FluentLanguageLoader) -> String {
    fl!(loader, "viewer-no-images")
}

/// Library-screen status when Down is pressed but no book is open (there is
/// no Viewer content to return to, so the navigation is refused).
pub(crate) fn no_open_book(loader: &FluentLanguageLoader) -> String {
    fl!(loader, "viewer-no-open-book")
}

// ---- Enum-dispatch label functions ----------------------------------------

/// Compact spread-mode label for the status line's `[mode · direction]` tail.
pub(crate) fn spread_label(loader: &FluentLanguageLoader, mode: SpreadMode) -> String {
    match mode {
        SpreadMode::Single => fl!(loader, "viewer-spread-single"),
        SpreadMode::Double => fl!(loader, "viewer-spread-double"),
        SpreadMode::Auto => fl!(loader, "viewer-spread-auto"),
    }
}

/// Compact reading-direction label for the status line's `[mode · direction]` tail.
pub(crate) fn direction_label(loader: &FluentLanguageLoader, dir: ReadingDirection) -> String {
    match dir {
        ReadingDirection::Ltr => fl!(loader, "viewer-direction-ltr"),
        ReadingDirection::Rtl => fl!(loader, "viewer-direction-rtl"),
    }
}

// ---- Parameterized error / status messages --------------------------------

pub(crate) use localized_error_text as backend_error_text;

pub(crate) fn localized_error_text(loader: &FluentLanguageLoader, error: &BackendError) -> String {
    match error {
        BackendError::EmptyBook => no_images(loader),
        BackendError::FormatDisabled { kind } => fl!(
            loader,
            "viewer-error-format-disabled",
            format = kind.to_string()
        ),
        BackendError::BookLocked => fl!(loader, "viewer-error-book-locked"),
        BackendError::WorkerUnavailable => fl!(loader, "viewer-error-worker-unavailable"),
        BackendError::StorageUnavailable => fl!(loader, "notice-web-storage-unavailable"),
        #[cfg(not(target_arch = "wasm32"))]
        BackendError::Missing { detail } => open_inaccessible(loader, detail),
        #[cfg(target_arch = "wasm32")]
        BackendError::Missing { .. } => fl!(loader, "viewer-error-not-in-storage"),
        BackendError::Other { detail } => detail.clone(),
    }
}

pub(crate) fn open_error(loader: &FluentLanguageLoader, error: &BackendError) -> String {
    fl!(
        loader,
        "viewer-open-error",
        error = backend_error_text(loader, error)
    )
}

/// Status line for a failed open whose source file is unreachable — moved, or on
/// a volume that isn't mounted. Names the book and explains in plain language;
/// `OpenBookUseCase::install` logs the underlying I/O error.
#[cfg(not(target_arch = "wasm32"))]
fn open_inaccessible(loader: &FluentLanguageLoader, title: &str) -> String {
    fl!(loader, "viewer-open-inaccessible", title = title)
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn web_picker_unavailable(loader: &FluentLanguageLoader) -> String {
    fl!(loader, "notice-web-picker-unavailable")
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn web_unsupported_files(loader: &FluentLanguageLoader, count: usize) -> String {
    fl!(loader, "notice-web-picker-unsupported", count = count)
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn web_unreadable_files(loader: &FluentLanguageLoader, count: usize) -> String {
    fl!(loader, "notice-web-picker-unreadable", count = count)
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn web_storage_full(loader: &FluentLanguageLoader) -> String {
    fl!(loader, "notice-web-storage-full")
}

/// Parenthesized marker for the trailing page of a spread that failed to decode.
/// `page_index` is 0-based.
pub(crate) fn page_unavailable(loader: &FluentLanguageLoader, page_index: usize) -> String {
    let page = crate::page_index::display_number(page_index) as i64;
    fl!(loader, "viewer-page-unavailable", page = page)
}

/// Status line when page `page_index` (0-based) of the current spread failed to decode.
pub(crate) fn page_decode_error(loader: &FluentLanguageLoader, page_index: usize) -> String {
    let page = crate::page_index::display_number(page_index);
    fl!(loader, "viewer-decode-error", page = page)
}

// ---- Notice messages -------------------------------------------------------

/// Notice when the open-path settings save (recents tracking) failed.
pub(crate) fn failed_save_settings(loader: &FluentLanguageLoader, e: &dyn Display) -> String {
    let error = e.to_string();
    fl!(
        loader,
        "notice-failed-save-settings",
        error = error.as_str()
    )
}

/// Notice when the open-path library save failed.
pub(crate) fn failed_save_library(loader: &FluentLanguageLoader, e: &dyn Display) -> String {
    let error = e.to_string();
    fl!(loader, "notice-failed-save-library", error = error.as_str())
}

/// Status line when saving settings from the dialog (or an override reset) failed.
pub(crate) fn could_not_save_settings(loader: &FluentLanguageLoader, e: &dyn Display) -> String {
    let error = e.to_string();
    fl!(
        loader,
        "notice-could-not-save-settings",
        error = error.as_str()
    )
}

/// Boot notice when persisted state failed to load.
/// `what` is the technical failure list (e.g. `"settings (...)"`) and stays
/// untranslated: when the settings file itself is corrupt the language
/// preference is unknown anyway.
pub(crate) fn load_failed(loader: &FluentLanguageLoader, what: &str) -> String {
    fl!(loader, "notice-load-failed", what = what)
}

/// Notice when every picked path was already in the library.
pub(crate) fn already_in_library(loader: &FluentLanguageLoader) -> String {
    fl!(loader, "notice-already-in-library")
}

/// Notice when the NavBar bookmark capsule is clicked but no continue-reading
/// bookmark is registered (or it points at a book no longer in the library).
pub(crate) fn bookmark_none(loader: &FluentLanguageLoader) -> String {
    fl!(loader, "notice-bookmark-none")
}

/// Notice after a successful add. `n` is the number of books added.
pub(crate) fn added_books(loader: &FluentLanguageLoader, n: usize) -> String {
    let n = n as i64;
    fl!(loader, "notice-added-books", n = n)
}

/// Notice when books were added but the library save failed.
pub(crate) fn added_books_save_failed(
    loader: &FluentLanguageLoader,
    n: usize,
    e: &dyn Display,
) -> String {
    let n = n as i64;
    let error = e.to_string();
    fl!(
        loader,
        "notice-added-books-save-failed",
        n = n,
        error = error.as_str()
    )
}

/// Notice when some books were added but some paths were rejected and skipped.
/// `n` is the number of books successfully added; `skipped` is the number of
/// paths rejected because they could not be opened as a book (no image pages,
/// or unreadable/unsupported); the user-facing wording says "no images" as a
/// deliberate simplification.
pub(crate) fn added_books_skipped(
    loader: &FluentLanguageLoader,
    n: usize,
    skipped: usize,
) -> String {
    let n = n as i64;
    let skipped = skipped as i64;
    fl!(
        loader,
        "notice-added-books-skipped",
        n = n,
        skipped = skipped
    )
}

/// Notice when all picked paths were rejected and nothing was added to the
/// library. `skipped` is the total number of paths rejected because they could
/// not be opened as a book (no image pages, or unreadable/unsupported); the
/// user-facing wording says "no images" as a deliberate simplification.
pub(crate) fn no_books_added_empty(loader: &FluentLanguageLoader, skipped: usize) -> String {
    let skipped = skipped as i64;
    fl!(loader, "notice-no-books-added-empty", skipped = skipped)
}

/// Transient bottom-strip progress while a bulk add probes each picked source
/// off the UI thread: `done` of `total` sources probed so far. Set on every
/// probe completion (issue 206), then overwritten by the final add notice once
/// every source has been classified.
pub(crate) fn adding_progress(loader: &FluentLanguageLoader, done: usize, total: usize) -> String {
    let done = done as i64;
    let total = total as i64;
    fl!(loader, "notice-adding-progress", done = done, total = total)
}

/// Notice when an existing library entry is auto-removed because its source
/// has no images. `title` is the book's display title.
pub(crate) fn empty_book_removed(loader: &FluentLanguageLoader, title: &str) -> String {
    fl!(loader, "notice-empty-book-removed", title = title)
}

// ---- Library screen messages ----------------------------------------------

/// Idle bottom-strip label on the Library screen: the total library book count.
///
/// Returns `String::new()` when `n == 0`: the empty-state panel already explains
/// an empty library, so an idle "0 books" in the strip would be noise. For
/// `n > 0` the count is rendered via the `library-count` Fluent plural select.
pub(crate) fn library_count_text(loader: &FluentLanguageLoader, n: usize) -> String {
    if n == 0 {
        return String::new();
    }
    let n = n as i64;
    fl!(loader, "library-count", n = n)
}

// ---- Selection toolbar messages -------------------------------------------

/// Toolbar count label.
///
/// When `total == 0`, returns the mode-indicator string (the
/// `selection-mode-label` FTL key, e.g. "Selection mode") rather than a count.
///
/// When `total > visible_selected`, some selected books are outside the visible
/// projection (filtered out by the current search query). The "(M outside search)"
/// form is shown to prevent silent off-screen deletion — it must appear ONLY when
/// `total` exceeds `visible_selected`.
///
/// When `total == visible_selected` (boundary: all selected books are visible),
/// the plain "N selected" form is used.
pub(crate) fn selection_count_text(
    loader: &FluentLanguageLoader,
    total: usize,
    visible_selected: usize,
) -> String {
    if total == 0 {
        return fl!(loader, "selection-mode-label");
    }
    let n = total as i64;
    if total > visible_selected {
        let m = (total - visible_selected) as i64;
        fl!(loader, "selection-count-outside", n = n, m = m)
    } else {
        fl!(loader, "selection-count", n = n)
    }
}

/// Toolbar select-all / deselect-all toggle label.
///
/// Returns the "Deselect all" label when `all_visible_selected` is `true`
/// (all currently visible books are already selected), otherwise returns
/// "Select all".
pub(crate) fn select_all_label(
    loader: &FluentLanguageLoader,
    all_visible_selected: bool,
) -> String {
    if all_visible_selected {
        fl!(loader, "selection-deselect-all")
    } else {
        fl!(loader, "selection-select-all")
    }
}

// ---- Confirm-delete dialog messages ---------------------------------------

/// Dialog title for the bulk-delete confirmation dialog.
/// `n` is the count of books to delete.
pub(crate) fn confirm_delete_title(loader: &FluentLanguageLoader, n: usize) -> String {
    let n = n as i64;
    fl!(loader, "confirm-delete-title", n = n)
}

/// Overflow line when the preview list is truncated.
/// `n` is the count of books not shown in the preview.
pub(crate) fn confirm_delete_more(loader: &FluentLanguageLoader, n: usize) -> String {
    let n = n as i64;
    fl!(loader, "confirm-delete-more", n = n)
}

/// Explanatory body line: what gets removed vs what stays on disk.
pub(crate) fn confirm_delete_keep_files(loader: &FluentLanguageLoader) -> String {
    fl!(loader, "confirm-delete-keep-files")
}

/// Warning shown when the currently open book is included in the delete set.
pub(crate) fn confirm_delete_open_book(loader: &FluentLanguageLoader) -> String {
    fl!(loader, "confirm-delete-open-book")
}

/// Warning shown when the selection spans books outside the current search filter.
/// `n` is the count of books outside the search projection.
pub(crate) fn confirm_delete_outside_search(loader: &FluentLanguageLoader, n: usize) -> String {
    let n = n as i64;
    fl!(loader, "confirm-delete-outside-search", n = n)
}

/// Notice after a successful bulk delete. `n` is the count of books deleted.
pub(crate) fn deleted_books(loader: &FluentLanguageLoader, n: usize) -> String {
    let n = n as i64;
    fl!(loader, "notice-deleted-books", n = n)
}

/// Notice when the library save failed after a bulk delete, meaning nothing
/// was actually removed.
pub(crate) fn delete_save_failed(loader: &FluentLanguageLoader, e: &dyn Display) -> String {
    let error = e.to_string();
    fl!(loader, "notice-delete-save-failed", error = error.as_str())
}

/// SelectionToolbar DangerButton label composed as "Delete (N)…".
///
/// Decision D1: a trailing parenthesized numeral + ellipsis is word-order-safe
/// in both en ("Delete (3)…") and ja ("削除 (3)…") — numerals are exempt from
/// the no-fragment-concatenation rule; only translated WORD fragments are banned.
pub(crate) fn selection_delete_label(loader: &FluentLanguageLoader, n: usize) -> String {
    format!("{} ({})…", fl!(loader, "selection-delete"), n)
}

// ---- Settings data-clearing messages (issue #178) -------------------------

/// Format a byte count with binary units and language-neutral symbols.
fn human_size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }

    // Promote a unit when rounding to one decimal would display 1024.0.
    let mut value = bytes as f64 / 1024.0;
    for unit in ["KB", "MB"] {
        if value < 1023.95 {
            return format!("{value:.1} {unit}");
        }
        value /= 1024.0;
    }
    format!("{value:.1} GB")
}

/// Status line after the user clears the reading history (library + recents).
pub(crate) fn reading_history_cleared(loader: &FluentLanguageLoader) -> String {
    fl!(loader, "settings-history-cleared")
}

/// Status line when clearing the reading history failed because the library or
/// settings save did not persist.
pub(crate) fn reading_history_clear_failed(loader: &FluentLanguageLoader) -> String {
    fl!(loader, "settings-history-clear-failed")
}

/// Status line for clearing the cover cache. The web worker supplies no report.
pub(crate) fn cover_cache_cleared(
    loader: &FluentLanguageLoader,
    report: Option<ClearCacheReport>,
) -> String {
    let Some(report) = report else {
        return fl!(loader, "settings-cache-cleared-without-count");
    };
    let n = report.removed_files as i64;
    let size = human_size(report.removed_bytes);
    fl!(
        loader,
        "settings-cache-cleared",
        n = n,
        size = size.as_str()
    )
}

// ---- Shortcuts help -------------------------------------------------------

/// Multi-line keyboard-shortcuts reference rendered read-only in the
/// ShortcutsOverlay.
pub(crate) fn shortcuts_help(loader: &FluentLanguageLoader) -> String {
    fl!(loader, "shortcuts-help")
}

// ---- Aggregator functions (require Wave 1B + Wave 2 types) ----------------

/// Format the viewer status line from a [`StatusContent`] snapshot.
pub(crate) fn format_status(loader: &FluentLanguageLoader, content: &StatusContent) -> String {
    match content.kind {
        StatusKind::NoFolder => no_folder_opened(loader),
        StatusKind::NoImages => no_images(loader),
        StatusKind::Pages => {
            let mode_label = spread_label(loader, content.spread);
            let dir_label = direction_label(loader, content.direction);
            format!("{}  [{} \u{00b7} {}]", content.pages, mode_label, dir_label)
        }
    }
}

/// Build the notices list from a [`NoticesContent`] snapshot.
pub(crate) fn format_notices(
    loader: &FluentLanguageLoader,
    content: &NoticesContent,
) -> Vec<String> {
    let mut notices = Vec::new();
    if content.listing_truncated {
        notices.push(fl!(loader, "notice-listing-truncated"));
    }
    if content.skipped > 0 {
        let detail = match content.skipped_detail {
            SkippedDetail::None => String::new(),
            SkippedDetail::Archive => fl!(loader, "notice-skipped-detail-archive"),
        };
        let n = content.skipped as i64;
        notices.push(fl!(
            loader,
            "notice-entries-skipped",
            n = n,
            detail = detail.as_str()
        ));
    }
    if let Some(e_str) = &content.leave_save_err {
        notices.push(failed_save_library(loader, e_str));
    }
    if let Some(e_str) = &content.settings_save_err {
        notices.push(failed_save_settings(loader, e_str));
    }
    if let Some(e_str) = &content.library_save_err {
        notices.push(failed_save_library(loader, e_str));
    }
    notices
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn storage_text(
    loader: &FluentLanguageLoader,
    status: &crate::platform::web::storage_status::StorageStatus,
    guidance: &crate::platform::web::storage_status::Guidance,
) -> (String, String, String, String) {
    use crate::platform::web::storage_status::{format_bytes, format_usage, Guidance};
    let unknown = fl!(loader, "storage-unknown");
    let (usage, percent) = status
        .usage
        .map(|usage| format_usage(usage, status.quota))
        .unwrap_or_else(|| (unknown.clone(), None));
    let quota = status.quota.map(format_bytes).unwrap_or(unknown);
    let usage = match percent {
        Some(percent) => fl!(
            loader,
            "storage-usage",
            usage = usage.as_str(),
            quota = quota.as_str(),
            percent = i64::from(percent)
        ),
        None => fl!(
            loader,
            "storage-usage-without-percent",
            usage = usage.as_str(),
            quota = quota.as_str()
        ),
    };
    let protected = match status.persisted {
        Some(true) => fl!(loader, "storage-protected"),
        Some(false) => fl!(loader, "storage-unprotected"),
        None => fl!(loader, "storage-protection-unknown"),
    };
    let notice = match guidance {
        Guidance::None => String::new(),
        Guidance::AddToHomeScreen => fl!(loader, "storage-add-home"),
        Guidance::PersistDenied => fl!(loader, "storage-denied"),
        Guidance::NearQuota => fl!(loader, "storage-near-quota"),
        Guidance::Evicted { count } => {
            let count = *count as i64;
            fl!(loader, "storage-evicted", count = count)
        }
    };
    (fl!(loader, "storage-title"), usage, protected, notice)
}

// ---- Tests ----------------------------------------------------------------

#[cfg(test)]
#[path = "dynamic/tests.rs"]
mod tests;
