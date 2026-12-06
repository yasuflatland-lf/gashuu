//! gashuu-core: Slint-independent domain + I/O for the gashuu manga viewer.
//!
//! This crate never depends on `slint`; it returns raw RGBA bytes + dimensions
//! so the presentation layer can convert them to `slint::Image`.

// unrar_sys omits advapi32 for RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
// OpenProcessToken, CryptAcquireContextW, CryptReleaseContext, and CryptGenRandom.
// Declare it here so core tests and downstream binaries inherit the Windows link.
#[cfg(windows)]
#[link(name = "advapi32")]
extern "system" {}

pub mod archive_loader;
#[cfg(any(test, not(target_arch = "wasm32")))]
pub(crate) mod atomic_write;
pub mod blob_store;
pub mod book_id;
pub mod cache;
pub mod cache_config;
pub mod error;
mod hex;
pub mod image_ops;
pub mod library;
pub mod library_store;
pub mod locale;
pub(crate) mod ordering;
mod page_count;
pub mod page_decode;
pub mod page_source;
mod persist;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod platform_dirs;
pub mod reading_progress;
pub mod search;
pub mod settings;
pub mod settings_store;
pub mod spread;
#[cfg(test)]
mod test_fixtures;
pub mod thumb_store;
pub mod thumbnail;
#[cfg(not(target_arch = "wasm32"))]
pub mod thumbnail_cache;
pub mod update;
pub mod view_modes;
pub mod view_override;
pub mod viewport;
pub mod window_geometry;

pub use archive_loader::{ArchiveKind, ArchiveLoader, ArchivePolicy, OpenedSource};
#[cfg(not(target_arch = "wasm32"))]
pub use blob_store::FsBlobStore;
#[cfg(test)]
pub use blob_store::MemoryBlobStore;
pub use blob_store::{BlobStore, LIBRARY_KEY, SETTINGS_KEY};
pub use book_id::{BookId, StoredBook};
pub use cache::{DecodedLru, ImageCache, DEFAULT_CAPACITY, DEFAULT_PREFETCH_RADIUS};
pub use cache_config::{CacheConfig, MAX_CACHE_CAPACITY, MAX_PREFETCH_RADIUS};
pub use error::CoreError;
pub use hex::lower_hex;
pub use image_ops::{
    check_pixel_limit, decode, decode_thumbnail, encode_qoi, DecodedImage, MAX_PIXELS,
};
pub use library::{
    canonical_identity, display_title, Book, Library, OpenRegistration, RemovalReport,
};
pub use library_store::{LibraryStore, LIBRARY_VERSION};
pub use locale::Language;
pub use page_count::PageCount;
pub use page_decode::{
    decode_with_fallback, DecodeFuture, Decoded, ImageCratePageDecoder, PageDecoder,
};
#[cfg(not(target_arch = "wasm32"))]
pub use page_source::FileReadAt;
#[cfg(feature = "rar")]
pub use page_source::RarSource;
pub use page_source::{FolderSource, PageEntry, PageSource, ReadAt, ReadAtCursor, ZipSource};
pub use persist::{DocumentStore, PersistedDocument};
pub use reading_progress::ReadingProgress;
pub use search::book_matches;
pub use settings::{Settings, MAX_RECENT_SOURCES, SETTINGS_VERSION};
pub use settings_store::SettingsStore;
pub use spread::{scrub_fraction_to_page, Spread, SpreadNavigation};
pub use thumb_store::{
    BookFingerprint, ClearCacheReport, ContentStamp, NullThumbStore, PruneCandidate, PrunePlan,
    PruneReport, ThumbSlot, ThumbStore, THUMB_FILE_EXTENSION,
};
pub use thumbnail::{
    generate_cover, generate_one_thumbnail, CoverContext, PageThumbContext, COVER_MAX_SIDE,
    DEFAULT_THUMB_MAX_SIDE,
};
#[cfg(not(target_arch = "wasm32"))]
pub use thumbnail_cache::FsThumbStore;
pub use update::asset::select_asset;
pub use update::check::{should_check, CHECK_INTERVAL_SECS};
pub use update::dialog::{
    focus_target_after_dialog, is_action_allowed, FocusTarget, ModalStack, UpdateDialogAction,
};
pub use update::packaging::{detect_packaging, Packaging, UpdateStrategy};
pub use update::release::{parse_latest_release, Asset, ReleaseInfo};
pub use update::verify::{is_verified, parse_sha256sums, sha256_hex};
pub use update::version::{is_update_available, should_notify};
pub use view_modes::{CoverMode, FitMode, KeyBindings, ReadingDirection, SpreadMode};
pub use view_override::{ResolvedView, ViewOverride};
pub use viewport::{
    anchored_zoom, centered_offset, clamp_offset, clamp_zoom, fit_scale, ViewPoint, ViewSize,
    ZOOM_MAX, ZOOM_MIN,
};
pub use window_geometry::{Rect, Restore, WindowGeometry, MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH};

#[cfg(feature = "testing")]
pub use page_source::MockPageSource;
