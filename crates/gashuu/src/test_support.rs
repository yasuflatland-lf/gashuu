//! Shared fixtures for UI tests.

use crate::add_controller::{ProbeKind, ProbeOutcome, ProbeSubject};
use crate::backend::{BackendError, OpenedBook};
use crate::{book_path, ViewerWindow};
use gashuu_core::{ArchiveLoader, ArchivePolicy, BookId, CoreError, PageCount, PageSource};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Once};

struct HeadlessPlatform;

impl slint::platform::Platform for HeadlessPlatform {
    fn create_window_adapter(
        &self,
    ) -> Result<Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
}

/// Create a window using the headless software renderer.
pub(crate) fn headless_window() -> ViewerWindow {
    // Slint stores the platform in a thread-local context.
    thread_local! { static INSTALL_PLATFORM: Once = const { Once::new() }; }
    INSTALL_PLATFORM.with(|install| {
        install.call_once(|| slint::platform::set_platform(Box::new(HeadlessPlatform)).unwrap());
    });
    ViewerWindow::new().unwrap()
}

/// Create `parent/name` with `pages` zero-byte PNG files for page listing tests.
pub(crate) fn make_book_dir(parent: &Path, name: &str, pages: usize) -> PathBuf {
    let dir = parent.join(name);
    std::fs::create_dir_all(&dir).expect("create book dir");
    for i in 0..pages {
        std::fs::write(dir.join(format!("page{i:03}.png")), []).expect("write page");
    }
    dir
}

pub(crate) fn open(path: &Path, policy: ArchivePolicy) -> Result<Arc<dyn PageSource>, CoreError> {
    ArchiveLoader::open_with_policy(path, policy)
}

pub(crate) fn probe_page_count(path: &Path, policy: ArchivePolicy) -> Result<PageCount, CoreError> {
    ArchiveLoader::probe_page_count_with_policy(path, policy)
}

pub(crate) fn opened(path: &Path) -> (BookId, Result<OpenedBook, BackendError>) {
    let id = book_path::request_id(path).unwrap();
    let result = OpenedBook::open_for_test(&id, Default::default(), Default::default());
    (id, result)
}

pub(crate) fn probe_path(index: usize, path: PathBuf, policy: ArchivePolicy) -> ProbeOutcome {
    let result = probe_page_count(&path, policy).map_err(|e| BackendError::from_core(&e));
    ProbeOutcome {
        index,
        subject: ProbeSubject::Path(path),
        kind: ProbeKind::from_probe(result),
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) fn book_path_exists(book: &gashuu_core::Book) -> bool {
    crate::book_path::exists(&crate::book_path::locate(book.id()))
}

#[cfg(target_arch = "wasm32")]
pub(crate) use crate::book_availability::is_available as book_path_exists;

mod tests {
    use super::*;
    use slint::ComponentHandle;

    #[test]
    fn headless_window_can_be_created_twice_in_one_process() {
        let first = headless_window();
        let second = headless_window();
        assert!(first.as_weak().upgrade().is_some());
        assert!(second.as_weak().upgrade().is_some());
    }

    #[test]
    fn make_book_dir_writes_the_requested_page_count() {
        let root = tempfile::tempdir().unwrap();
        let book = make_book_dir(root.path(), "b", 3);
        assert_eq!(book, root.path().join("b"));
        assert_eq!(std::fs::read_dir(&book).unwrap().count(), 3);
        let source = ArchiveLoader::open_with_policy(&book, ArchivePolicy::default()).unwrap();
        assert_eq!(source.list_pages().len(), 3);
    }
}
