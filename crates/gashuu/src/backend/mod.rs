//! Asynchronous access to books from the UI thread.

use gashuu_core::{
    ArchiveKind, ArchivePolicy, BookId, CacheConfig, CoreError, DecodedImage, ThumbStore,
};
use std::fmt;
use std::num::NonZeroUsize;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

pub(crate) mod cover_mem;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod desktop;
#[cfg(test)]
pub(crate) mod fake;
#[cfg(not(target_arch = "wasm32"))]
mod lanes;
#[cfg(target_arch = "wasm32")]
mod unavailable;
#[cfg(target_arch = "wasm32")]
pub(crate) mod web;
#[cfg(any(test, target_arch = "wasm32"))]
mod web_client;

/// Book access, import, and thumbnail storage shared by UI wiring.
#[derive(Clone)]
pub(crate) struct BookServices {
    pub(crate) backend: Rc<dyn BookBackend>,
    pub(crate) importer: Option<Rc<dyn BookImporter>>,
    pub(crate) thumb_store: Arc<dyn ThumbStore>,
}

/// Every `Done` passed to a backend is:
/// - invoked **at most once**;
/// - invoked **on the UI thread** (the Slint event-loop thread);
/// - **never invoked synchronously inside the call that received it**, even for an in-memory hit;
/// - **dropped without being invoked** if its session was closed (`close`) or its cover
///   generation was cancelled (`cancel_covers`) before delivery, or its import was
///   cancelled through `pending_canceller` before being posted.
///
/// Session and cover generation liveness are checked again on the UI thread just before invocation.
/// So after `close(s)` returns, no `Done` for `s` ever runs. Callers keep their own
/// epoch guards: the backend does not know about UI generations.
pub(crate) type Done<T> = Box<dyn FnOnce(T) + Send + 'static>;

type ImageResult = Result<Arc<DecodedImage>, BackendError>;
type CountResult = Result<NonZeroUsize, BackendError>;

/// Backend-issued handle for one opened book. Never reused within a process.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct SessionId(u64);

impl SessionId {
    pub(super) fn new(raw: u64) -> Self {
        Self(raw)
    }

    fn allocate() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let raw = NEXT
            .try_update(Relaxed, Relaxed, |id| id.checked_add(1))
            .expect("session IDs exhausted");
        Self::new(raw)
    }

    #[cfg(test)]
    pub(crate) fn for_test(raw: u64) -> Self {
        Self(raw)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BackendError {
    /// The book has zero image pages.
    EmptyBook,
    /// Rejected by the archive policy.
    FormatDisabled { kind: ArchiveKind },
    #[cfg_attr(
        not(any(test, target_arch = "wasm32")),
        allow(dead_code, reason = "reported by the web backend")
    )]
    BookLocked,
    #[cfg_attr(
        not(any(test, target_arch = "wasm32")),
        allow(dead_code, reason = "reported by the web backend")
    )]
    StorageUnavailable,
    #[cfg_attr(
        not(any(test, target_arch = "wasm32")),
        allow(dead_code, reason = "reported by the web backend")
    )]
    WorkerUnavailable,
    /// The book's location no longer exists.
    Missing { detail: String },
    /// The display text of another error.
    Other { detail: String },
}

impl BackendError {
    #[cfg(not(target_arch = "wasm32"))]
    fn for_open(path: &Path, error: &CoreError) -> Self {
        if crate::book_path::exists(path) {
            Self::from_core(error)
        } else {
            Self::Missing {
                detail: error.to_string(),
            }
        }
    }

    pub(crate) fn from_core(error: &CoreError) -> Self {
        match error {
            CoreError::EmptyBook { .. } => Self::EmptyBook,
            CoreError::FormatDisabled { kind } => Self::FormatDisabled { kind: *kind },
            _ => Self::Other {
                detail: error.to_string(),
            },
        }
    }
}

#[cfg(any(test, target_arch = "wasm32"))]
impl From<gashuu_worker::wire_error::WireError> for BackendError {
    fn from(error: gashuu_worker::wire_error::WireError) -> Self {
        use gashuu_worker::wire_error::WireError;
        match error {
            WireError::EmptyBook => Self::EmptyBook,
            WireError::FormatDisabled { kind } => Self::FormatDisabled { kind },
            WireError::BookLocked => Self::BookLocked,
            WireError::StorageUnavailable => Self::StorageUnavailable,
            WireError::Missing { id } => Self::Missing { detail: id },
            WireError::Other { detail } => Self::Other { detail },
        }
    }
}

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyBook => f.write_str("no images found in book"),
            Self::FormatDisabled { kind } => {
                write!(f, "{kind} support is disabled in safer mode")
            }
            Self::BookLocked => f.write_str("book is locked"),
            Self::StorageUnavailable => f.write_str("browser storage unavailable"),
            Self::WorkerUnavailable => f.write_str("background worker unavailable"),
            Self::Missing { detail } | Self::Other { detail } => f.write_str(detail),
        }
    }
}

/// A successful open, including a source with zero pages. The open use case
/// owns the rejection of empty books (ADR-0009).
pub(crate) struct OpenedBook {
    pub(crate) session: SessionId,
    /// Canonical identity resolved by the backend.
    pub(crate) id: BookId,
    pub(crate) page_count: usize,
    pub(crate) skipped: usize,
    pub(crate) listing_truncated: bool,
    /// Folder source. Always false on web.
    pub(crate) is_dir: bool,
}

pub(crate) struct SpreadPages {
    pub(crate) leading: (usize, ImageResult),
    pub(crate) trailing: Option<(usize, ImageResult)>,
}

pub(crate) trait BookBackend {
    /// Open an ID and create a session using the given cache configuration.
    fn open(
        &self,
        id: &BookId,
        policy: ArchivePolicy,
        cache: CacheConfig,
        done: Done<Result<OpenedBook, BackendError>>,
    );
    /// Release the source and cache and drop pending deliveries. Unknown IDs are ignored.
    fn close(&self, session: SessionId);
    /// Memory lookup only. A hit promotes the entry and warms neighbours.
    fn cached_page(&self, session: SessionId, index: usize) -> Option<Arc<DecodedImage>>;
    /// Decode or serve both requested slots from cache and deliver them together.
    fn decode_spread(
        &self,
        session: SessionId,
        leading: usize,
        trailing: Option<usize>,
        done: Done<SpreadPages>,
    );
    /// One strip thumbnail, scaled to at most `max_side` and persisted on desktop.
    fn thumbnail(&self, session: SessionId, index: usize, max_side: u32, done: Done<ImageResult>);
    /// Page zero scaled to at most `max_side`, with an optional count. The count
    /// is delivered only on cover success. A hit needs an extra open for the
    /// count and reports an empty book through the count callback. A miss
    /// reports an empty book through the cover callback. Order is unspecified.
    /// `policy` gates every archive open made by this call.
    fn cover(
        &self,
        id: &BookId,
        policy: ArchivePolicy,
        max_side: u32,
        on_cover: Done<ImageResult>,
        on_count: Option<Done<CountResult>>,
    );
    /// Drop callbacks for cover requests issued before this call.
    fn cancel_covers(&self);
    /// Resolve the page count without creating a session.
    fn probe_page_count(&self, id: &BookId, policy: ArchivePolicy, done: Done<CountResult>);
}

pub(crate) fn platform_backend(thumbs: Arc<dyn ThumbStore>) -> Rc<dyn BookBackend> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        Rc::new(desktop::DesktopBackend::new(thumbs))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = thumbs;
        web::shared()
            .map(|backend| backend as Rc<dyn BookBackend>)
            .unwrap_or_else(|error| Rc::new(unavailable::UnavailableBackend::new(error)))
    }
}

#[cfg(any(test, target_arch = "wasm32"))]
pub(crate) use importer::SweepReport;
pub(crate) use importer::{BookImporter, CancelPending, DiscardUpload, ImportedBook};

mod importer {
    use super::{BackendError, Done};
    use crate::picker::UploadHandle;
    use gashuu_core::{ArchivePolicy, BookId};
    use std::{num::NonZeroUsize, rc::Rc, sync::Arc};

    #[derive(Debug)]
    pub(crate) struct ImportedBook {
        pub duplicate: bool,
        pub id: BookId,
        pub title: String,
        pub page_count: NonZeroUsize,
    }

    #[cfg_attr(not(any(test, target_arch = "wasm32")), allow(dead_code))]
    pub(crate) struct SweepReport {
        pub removed: u32,
        pub skipped_recent: u32,
        pub skipped_locked: u32,
        pub present: Vec<BookId>,
    }

    pub(crate) type DiscardUpload = Arc<dyn Fn(&BookId) + Send + Sync>;
    pub(crate) type CancelPending = Rc<dyn Fn()>;

    pub(crate) trait BookImporter {
        fn import(
            &self,
            file: UploadHandle,
            policy: ArchivePolicy,
            done: Done<Result<ImportedBook, BackendError>>,
        );
        fn sweep(&self, keep: Vec<BookId>, explicit_clear: bool, done: Done<SweepReport>);
        fn discard(&self, id: &BookId);
        /// A cleanup callback that a Send completion can invoke on the UI thread.
        fn discarder(&self) -> DiscardUpload;
        /// Returns a UI-thread hook that drops queued imports and their files and
        /// callbacks without invoking the callbacks. Sweeps and deletes keep
        /// their order, and the in-flight import is unaffected.
        fn pending_canceller(&self) -> CancelPending;
    }
}

pub(crate) fn platform_importer() -> Option<Rc<dyn BookImporter>> {
    #[cfg(target_arch = "wasm32")]
    return web::shared()
        .ok()
        .map(|backend| backend as Rc<dyn BookImporter>);
    #[cfg(not(target_arch = "wasm32"))]
    return None;
}

#[cfg(test)]
#[path = "port_tests.rs"]
mod tests;

#[cfg(test)]
fn test_book(parent: &std::path::Path, pages: usize) -> std::path::PathBuf {
    let path = parent.join("book");
    std::fs::create_dir(&path).unwrap();
    for index in 0..pages {
        image::RgbaImage::new(4, 2)
            .save(path.join(format!("{index:03}.png")))
            .unwrap();
    }
    path
}

#[cfg(test)]
fn test_callback<T: Send + 'static>() -> (Done<T>, std::sync::mpsc::Receiver<T>) {
    let (tx, rx) = std::sync::mpsc::channel();
    (Box::new(move |result| tx.send(result).unwrap()), rx)
}
