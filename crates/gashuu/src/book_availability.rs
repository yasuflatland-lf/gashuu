//! Book availability is a derived, eventually consistent display hint. The UI
//! thread reads an in-memory inventory and never probes the filesystem for it.
//! Unknown books are shown as available on both platforms. Opening a book
//! still reports source errors through the normal open path.

use gashuu_core::Book;

#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) fn book_path_exists(book: &Book) -> bool {
    crate::book_path::exists(&crate::book_path::locate(book.id()))
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use desktop::{desktop_inventory, request_check};

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn is_available(book: &Book) -> bool {
    desktop_inventory().is_available(book.id())
}

#[cfg(not(target_arch = "wasm32"))]
mod desktop {
    use crate::ui_marshal::{Epoch, EpochCounter, EpochGuard};
    use gashuu_core::BookId;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;
    use std::sync::{mpsc, Arc, OnceLock};
    use std::thread;

    #[derive(Default)]
    pub(crate) struct DesktopAvailability {
        cache: RefCell<HashMap<BookId, bool>>,
        checks: EpochCounter,
    }

    impl DesktopAvailability {
        pub(super) fn is_available(&self, id: &BookId) -> bool {
            self.cache.borrow().get(id).copied().unwrap_or(true)
        }

        pub(crate) fn begin_check(&self) -> EpochGuard {
            self.checks.advance()
        }

        pub(crate) fn apply(
            &self,
            epoch: Epoch,
            results: Vec<(BookId, bool)>,
        ) -> Option<Vec<(BookId, bool)>> {
            if !self.checks.is_current(epoch) {
                return None;
            }

            let mut cache = self.cache.borrow_mut();
            let mut changed = Vec::new();
            for (id, available) in results {
                let previous = cache.insert(id.clone(), available).unwrap_or(true);
                if previous != available {
                    changed.push((id, available));
                }
            }
            Some(changed)
        }
    }

    pub(crate) fn desktop_inventory() -> Rc<DesktopAvailability> {
        thread_local! {
            static INVENTORY: Rc<DesktopAvailability> = Rc::new(DesktopAvailability::default());
        }
        INVENTORY.with(Rc::clone)
    }

    type CheckDone = Box<dyn FnOnce(Epoch, Vec<(BookId, bool)>) + Send>;

    struct Job {
        guard: EpochGuard,
        ids: Vec<BookId>,
        done: CheckDone,
    }

    pub(super) struct AvailabilityProber {
        jobs: mpsc::Sender<Job>,
    }

    impl AvailabilityProber {
        pub(super) fn with_stat(stat: Arc<dyn Fn(&BookId) -> bool + Send + Sync>) -> Self {
            let (jobs, pending) = mpsc::channel::<Job>();
            thread::Builder::new()
                .name("gashuu-availability".into())
                .spawn(move || {
                    'jobs: while let Ok(mut job) = pending.recv() {
                        while let Ok(newer) = pending.try_recv() {
                            job = newer;
                        }

                        let mut results = Vec::with_capacity(job.ids.len());
                        for id in job.ids {
                            if !job.guard.is_current() {
                                continue 'jobs;
                            }
                            let available = stat(&id);
                            results.push((id, available));
                        }
                        // A newer request may arrive during the final stat.
                        if job.guard.is_current() {
                            (job.done)(job.guard.epoch(), results);
                        }
                    }
                })
                .expect("spawn book availability worker");
            Self { jobs }
        }

        pub(super) fn submit(
            &self,
            guard: EpochGuard,
            ids: Vec<BookId>,
            done: impl FnOnce(Epoch, Vec<(BookId, bool)>) + Send + 'static,
        ) {
            let job = Job {
                guard,
                ids,
                done: Box::new(done),
            };
            if self.jobs.send(job).is_err() {
                tracing::warn!("book availability worker disconnected");
            }
        }
    }

    pub(crate) fn request_check(
        guard: EpochGuard,
        ids: Vec<BookId>,
        done: impl FnOnce(Epoch, Vec<(BookId, bool)>) + Send + 'static,
    ) {
        static PROBER: OnceLock<AvailabilityProber> = OnceLock::new();
        let prober = PROBER.get_or_init(|| {
            AvailabilityProber::with_stat(Arc::new(|id| {
                crate::book_path::exists(&crate::book_path::locate(id))
            }))
        });
        prober.submit(guard, ids, done);
    }
}

#[cfg(any(test, target_arch = "wasm32"))]
pub(crate) use web::WebAvailability;

#[cfg(any(test, target_arch = "wasm32"))]
mod web {
    use gashuu_core::BookId;
    use std::{
        collections::HashSet,
        sync::{Arc, Mutex},
    };

    #[derive(Default)]
    enum Inventory {
        #[default]
        Unknown,
        Known(HashSet<BookId>),
    }

    #[derive(Clone, Default)]
    pub(crate) struct WebAvailability(Arc<Mutex<Inventory>>);

    impl WebAvailability {
        pub(crate) fn contains(&self, id: &BookId) -> bool {
            match &*self.0.lock().unwrap() {
                Inventory::Unknown => true,
                Inventory::Known(set) => set.contains(id),
            }
        }
        pub(crate) fn replace(&self, present: Vec<BookId>) {
            *self.0.lock().unwrap() = Inventory::Known(present.into_iter().collect());
        }
        pub(crate) fn insert(&self, id: &BookId) {
            if let Inventory::Known(set) = &mut *self.0.lock().unwrap() {
                set.insert(id.clone());
            }
        }
        pub(crate) fn remove(&self, id: &BookId) {
            if let Inventory::Known(set) = &mut *self.0.lock().unwrap() {
                set.remove(id);
            }
        }
    }
}

#[cfg(any(test, target_arch = "wasm32"))]
pub(crate) fn web_inventory() -> WebAvailability {
    thread_local! { static INVENTORY: WebAvailability = WebAvailability::default(); }
    INVENTORY.with(Clone::clone)
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn is_available(book: &Book) -> bool {
    web_inventory().contains(book.id())
}

#[cfg(all(test, target_arch = "wasm32"))]
pub(crate) use is_available as book_path_exists;

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::desktop::{AvailabilityProber, DesktopAvailability};
    use super::*;
    use crate::ui_marshal::EpochCounter;
    use gashuu_core::{BookId, Library};
    use std::sync::{mpsc, Arc, Barrier};
    use std::thread;
    use std::time::Duration;

    const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

    #[test]
    fn unknown_book_is_available_until_checked() {
        let inventory = DesktopAvailability::default();
        let id = BookId::new("/manga/missing.cbz");

        let epoch = inventory.begin_check().epoch();
        assert!(inventory.is_available(&id));
        assert_eq!(
            inventory.apply(epoch, vec![(id.clone(), false)]),
            Some(vec![(id.clone(), false)])
        );
        assert!(!inventory.is_available(&id));
    }

    #[test]
    fn stale_generation_results_are_ignored() {
        let inventory = DesktopAvailability::default();
        let id = BookId::new("/manga/missing.cbz");
        let stale = inventory.begin_check();
        let current = inventory.begin_check();

        assert_eq!(
            inventory.apply(current.epoch(), vec![(id.clone(), false)]),
            Some(vec![(id.clone(), false)])
        );
        assert_eq!(
            inventory.apply(stale.epoch(), vec![(id.clone(), true)]),
            None
        );
        assert!(!inventory.is_available(&id));
    }

    #[test]
    fn apply_returns_only_changed_entries() {
        let inventory = DesktopAvailability::default();
        let present = BookId::new("/manga/present.cbz");
        let missing = BookId::new("/manga/missing.cbz");
        let restored = BookId::new("/manga/restored.cbz");
        let epoch = inventory.begin_check().epoch();
        assert_eq!(
            inventory.apply(
                epoch,
                vec![
                    (present.clone(), true),
                    (missing.clone(), false),
                    (restored.clone(), false),
                ],
            ),
            Some(vec![(missing.clone(), false), (restored.clone(), false)])
        );

        let epoch = inventory.begin_check().epoch();
        assert_eq!(
            inventory.apply(
                epoch,
                vec![(present, true), (missing, false), (restored.clone(), true),],
            ),
            Some(vec![(restored.clone(), true)])
        );
        assert!(inventory.is_available(&restored));
    }

    #[test]
    fn prober_reports_each_id_with_the_injected_stat() {
        let present = BookId::new("/manga/present.cbz");
        let missing = BookId::new("/manga/missing.cbz");
        let prober = AvailabilityProber::with_stat(Arc::new({
            let present = present.clone();
            move |id| id == &present
        }));
        let (done, result) = mpsc::channel();

        let guard = EpochCounter::new().advance();
        let epoch = guard.epoch();
        prober.submit(
            guard,
            vec![present.clone(), missing.clone()],
            move |gen, results| {
                done.send((gen, results)).unwrap();
            },
        );

        assert_eq!(
            result.recv_timeout(PROBE_TIMEOUT).unwrap(),
            (epoch, vec![(present, true), (missing, false)])
        );
    }

    #[test]
    fn newer_job_supersedes_an_older_one() {
        let old = BookId::new("/manga/old.cbz");
        let skipped = BookId::new("/manga/skipped.cbz");
        let new = BookId::new("/manga/new.cbz");
        let barrier = Arc::new(Barrier::new(2));
        let (started, waiting) = mpsc::channel();
        let prober = AvailabilityProber::with_stat(Arc::new({
            let old = old.clone();
            let new = new.clone();
            let barrier = Arc::clone(&barrier);
            move |id| {
                if id == &old {
                    started.send(()).unwrap();
                    barrier.wait();
                } else {
                    assert_eq!(id, &new);
                }
                true
            }
        }));
        let (old_done, old_result) = mpsc::channel();
        let (new_done, new_result) = mpsc::channel();

        let epochs = EpochCounter::new();
        prober.submit(epochs.advance(), vec![old, skipped], move |gen, _| {
            old_done.send(gen).unwrap();
        });
        waiting.recv_timeout(PROBE_TIMEOUT).unwrap();
        let guard = epochs.advance();
        let epoch = guard.epoch();
        prober.submit(guard, vec![new.clone()], move |gen, results| {
            new_done.send((gen, results)).unwrap();
        });
        barrier.wait();

        assert_eq!(
            new_result.recv_timeout(PROBE_TIMEOUT).unwrap(),
            (epoch, vec![(new, true)])
        );
        assert_eq!(old_result.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    }

    #[test]
    fn supersession_during_final_stat_drops_only_the_stale_job() {
        let epochs = EpochCounter::new();
        let (started, waiting) = mpsc::channel();
        let (release, blocked) = mpsc::channel();
        let blocked = std::sync::Mutex::new(blocked);
        let prober = AvailabilityProber::with_stat(Arc::new(move |_| {
            started.send(()).unwrap();
            blocked.lock().unwrap().recv_timeout(PROBE_TIMEOUT).unwrap();
            true
        }));
        let (done, result) = mpsc::channel();
        prober.submit(
            epochs.advance(),
            vec![BookId::new("/manga/old.cbz")],
            move |_, _| done.send(()).unwrap(),
        );
        waiting.recv_timeout(PROBE_TIMEOUT).unwrap();
        let guard = epochs.advance();
        release.send(()).unwrap();

        assert_eq!(
            result.recv_timeout(PROBE_TIMEOUT),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );

        let epoch = guard.epoch();
        let (done, result) = mpsc::channel();
        prober.submit(guard, vec![], move |epoch, _| done.send(epoch).unwrap());
        assert_eq!(result.recv_timeout(PROBE_TIMEOUT), Ok(epoch));
    }

    #[test]
    fn prober_never_stats_on_the_calling_thread() {
        let caller = thread::current().id();
        let (stat_thread, recorded) = mpsc::channel();
        let prober = AvailabilityProber::with_stat(Arc::new(move |_| {
            stat_thread.send(thread::current().id()).unwrap();
            true
        }));

        prober.submit(
            EpochCounter::new().advance(),
            vec![BookId::new("/manga/book.cbz")],
            |_, _| {},
        );

        assert_ne!(recorded.recv_timeout(PROBE_TIMEOUT).unwrap(), caller);
    }

    #[test]
    fn book_path_exists_reflects_path_existence() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Series.1997");
        std::fs::create_dir(&folder).unwrap();
        let mut library = Library::new();
        let (present_id, title) = crate::book_path::identify(&folder, true).unwrap();
        let missing_id = BookId::new("/manga/missing.cbz");
        library.add(present_id.clone(), title);
        library.register_opened(&missing_id, "missing", None);
        let present = library
            .books()
            .iter()
            .find(|book| book.id() == &present_id)
            .unwrap();
        let missing = library
            .books()
            .iter()
            .find(|book| book.id() == &missing_id)
            .unwrap();
        assert!(book_path_exists(present));
        assert!(!book_path_exists(missing));
    }
}

#[cfg(test)]
#[test]
fn web_inventory_tracks_import_and_removal_after_sweep() {
    use gashuu_core::BookId;
    let inventory = WebAvailability::default();
    let a = BookId::new("books/a/book");
    let b = BookId::new("books/b/book");
    assert!(inventory.contains(&a));
    inventory.replace(vec![b.clone()]);
    assert!(!inventory.contains(&a));
    assert!(inventory.contains(&b));
    inventory.insert(&a);
    assert!(inventory.contains(&a));
    inventory.remove(&b);
    assert!(!inventory.contains(&b));
}

#[cfg(test)]
#[test]
fn web_inventory_unknown_admits_every_book() {
    let inventory = WebAvailability::default();
    let a = gashuu_core::BookId::new("a");
    let b = gashuu_core::BookId::new("b");
    assert!(inventory.contains(&a) && inventory.contains(&b));
    inventory.replace(vec![a.clone()]);
    assert!(inventory.contains(&a));
    assert!(!inventory.contains(&b));
    inventory.insert(&b);
    assert!(inventory.contains(&b));
    inventory.remove(&a);
    assert!(!inventory.contains(&a));
}
