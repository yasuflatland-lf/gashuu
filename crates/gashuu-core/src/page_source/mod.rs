mod entry_policy;
mod folder;
mod listing;
#[cfg(feature = "rar")]
mod rar;
mod read_at;
mod zip;
pub use folder::FolderSource;
#[cfg(feature = "rar")]
pub use rar::RarSource;
#[cfg(not(target_arch = "wasm32"))]
pub use read_at::FileReadAt;
pub use read_at::{ReadAt, ReadAtCursor};
pub use zip::ZipSource;

use crate::error::CoreError;

/// A single page in a source: a display/identity name only. Bytes are ALWAYS
/// retrieved via `read_bytes(index)`; the abstraction carries no filesystem path
/// because archive entries have none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageEntry {
    /// Display/identity name (typically the file name or flattened archive entry name).
    pub name: String,
}

/// An ordered collection of image pages with raw byte access by index.
///
/// Implementations must keep the page list stable for the lifetime of the
/// instance, and `read_bytes(index)` must return [`CoreError::IndexOutOfRange`]
/// when `index >= page_count()`.
///
/// The `Send + Sync` bound lets `ImageCache` share the source as `Arc<dyn PageSource>`
/// with rayon worker threads during background prefetch. `read_bytes` may therefore
/// be called concurrently. [`ZipSource`] clones its parsed archive for each read,
/// giving each thread an independent cursor over the shared bytes.
#[cfg_attr(feature = "testing", mockall::automock)]
pub trait PageSource: Send + Sync {
    /// All pages in display order.
    fn list_pages(&self) -> Vec<PageEntry>;
    /// Number of pages, equal to the length of the list returned by `list_pages`.
    /// Sources override this to avoid allocating the name list.
    fn page_count(&self) -> usize {
        self.list_pages().len()
    }
    /// Read the raw, still-encoded bytes of the page at `index`.
    fn read_bytes(&self, index: usize) -> Result<Vec<u8>, CoreError>;
    /// Entries silently dropped during `open`. Implementations increment this
    /// for entries they cannot safely include — e.g. unreadable directory
    /// entries in `FolderSource`; zip-slip, oversized, or corrupt entries in
    /// `ZipSource`. Default 0; concrete sources override.
    fn skipped_count(&self) -> usize {
        0
    }
    /// Whether the source's page listing was cut short by an error rather than
    /// completing normally. `false` for a complete listing (the default, and
    /// always false for `FolderSource`/`ZipSource`, whose walks are resumable).
    /// When the `rar` feature is on, `RarSource` returns `true` if a damaged header ended `unrar`'s
    /// non-resumable `List` iterator: the pages returned are a prefix of the
    /// archive and an unknown number of later pages are missing. Distinct from
    /// `skipped_count`, which counts individual entries dropped from an
    /// otherwise complete listing.
    fn listing_truncated(&self) -> bool {
        false
    }
}

#[cfg(all(test, feature = "testing"))]
mod tests {
    use super::*;

    #[test]
    fn mock_page_source_returns_configured_pages() {
        let mut mock = MockPageSource::new();
        mock.expect_list_pages().returning(|| {
            vec![PageEntry {
                name: "a.png".into(),
            }]
        });
        mock.expect_read_bytes().returning(|_| Ok(vec![1, 2, 3]));

        assert_eq!(mock.list_pages().len(), 1);
        assert_eq!(mock.read_bytes(0).unwrap(), vec![1, 2, 3]);
    }

    #[test]
    fn page_entry_carries_name_only() {
        // Exhaustive struct literal: adding any non-defaulting field to PageEntry breaks
        // this compile — a shape tripwire, not a runtime guarantee about index↔name↔bytes.
        let entry = PageEntry { name: "x".into() };
        assert_eq!(entry.name, "x");
    }
}

#[cfg(all(test, feature = "testing"))]
mod send_sync_tests {
    use super::*;
    use std::sync::Arc;

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn page_source_impls_are_send_sync() {
        // FolderSource and the generated mock must both satisfy the supertrait so
        // they can become `Arc<dyn PageSource>` shared with rayon.
        assert_send_sync::<FolderSource>();
        assert_send_sync::<ZipSource>();
        #[cfg(feature = "rar")]
        assert_send_sync::<RarSource>();
        assert_send_sync::<MockPageSource>();
        // And the trait object itself must be Send + Sync.
        fn _accepts(_: Arc<dyn PageSource>) {}
    }
}
