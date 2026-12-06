//! Epoch guards for backend completions and result slots for async controllers.

use crate::{backend::Done, ViewerWindow};
use std::cell::RefCell;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

/// Upgrade a window `Weak` and run `f` with the live `ViewerWindow`, or no-op if
/// the window is gone (teardown race). Replaces the repeated
/// `let Some(ui) = ui_weak.upgrade() else { return; };` preamble.
pub(crate) fn with_ui(weak: &slint::Weak<ViewerWindow>, f: impl FnOnce(ViewerWindow)) {
    if let Some(ui) = weak.upgrade() {
        f(ui);
    }
}

/// One generation of an async stream. Always in `1..=i32::MAX`, so it crosses a
/// Slint `int` callback losslessly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Epoch(NonZeroU32);

impl Epoch {
    const FIRST: Self = Self(NonZeroU32::MIN);

    pub(crate) fn get(self) -> u32 {
        self.0.get()
    }

    pub(crate) fn to_slint(self) -> i32 {
        self.get() as i32
    }

    /// `None` for 0 and negative values.
    pub(crate) fn from_slint(raw: i32) -> Option<Self> {
        NonZeroU32::new(u32::try_from(raw).ok()?).map(Self)
    }

    /// Wraps from `i32::MAX` to 1. A stale guard can match again only after
    /// `i32::MAX - 1` further advances while it is pending.
    fn successor(self) -> Self {
        if self.get() == i32::MAX as u32 {
            Self::FIRST
        } else {
            Self(self.0.saturating_add(1))
        }
    }
}

/// Thread-safe source of epochs, shared by clone. Starts with epoch 1 current.
#[derive(Debug, Clone)]
pub(crate) struct EpochCounter(Arc<AtomicU32>);

impl EpochCounter {
    pub(crate) fn new() -> Self {
        Self(Arc::new(AtomicU32::new(Epoch::FIRST.get())))
    }

    /// Start a new generation, invalidating the earlier guards.
    pub(crate) fn advance(&self) -> EpochGuard {
        let previous = self
            .0
            .try_update(Relaxed, Relaxed, |raw| {
                Some(Self::epoch(raw).successor().get())
            })
            .expect("epoch updates always succeed");
        EpochGuard {
            counter: self.clone(),
            epoch: Self::epoch(previous).successor(),
        }
    }

    /// A guard for the live generation.
    pub(crate) fn current(&self) -> EpochGuard {
        EpochGuard {
            counter: self.clone(),
            epoch: Self::epoch(self.0.load(Relaxed)),
        }
    }

    pub(crate) fn is_current(&self, epoch: Epoch) -> bool {
        self.0.load(Relaxed) == epoch.get()
    }

    fn epoch(raw: u32) -> Epoch {
        Epoch(NonZeroU32::new(raw).expect("epoch counter is nonzero"))
    }
}

impl Default for EpochCounter {
    fn default() -> Self {
        Self::new()
    }
}

/// An epoch and the counter that issued it, shareable with a worker.
#[derive(Debug, Clone)]
pub(crate) struct EpochGuard {
    counter: EpochCounter,
    epoch: Epoch,
}

impl EpochGuard {
    pub(crate) fn epoch(&self) -> Epoch {
        self.epoch
    }

    pub(crate) fn is_current(&self) -> bool {
        self.counter.is_current(self.epoch)
    }
}

/// Build a completion that checks the current UI epoch and the window lifetime.
pub(crate) fn ui_done<T: Send + 'static>(
    weak: slint::Weak<ViewerWindow>,
    guard: EpochGuard,
    body: impl FnOnce(&ViewerWindow, T) + Send + 'static,
) -> Done<T> {
    Box::new(move |result| {
        if !guard.is_current() {
            return;
        }
        if let Some(ui) = weak.upgrade() {
            body(&ui, result);
        }
    })
}

/// Epoch-guarded, take-once result slot for one async generation at a time.
pub(crate) struct Generation<T> {
    epochs: EpochCounter,
    slot: RefCell<Option<Arc<Mutex<T>>>>,
}

/// Worker handle for delivering results to one generation's slot.
pub(crate) struct Ticket<T> {
    guard: EpochGuard,
    slot: Arc<Mutex<T>>,
}

impl<T> Clone for Ticket<T> {
    fn clone(&self) -> Self {
        Self {
            guard: self.guard.clone(),
            slot: Arc::clone(&self.slot),
        }
    }
}

impl<T: Default> Generation<T> {
    pub(crate) fn new() -> Self {
        Self {
            epochs: EpochCounter::new(),
            slot: RefCell::default(),
        }
    }

    pub(crate) fn begin(&self) -> Ticket<T> {
        let guard = self.epochs.advance();
        let slot = Arc::new(Mutex::new(T::default()));
        *self.slot.borrow_mut() = Some(Arc::clone(&slot));
        Ticket { guard, slot }
    }

    pub(crate) fn take(&self, epoch: Epoch) -> Option<T> {
        if !self.epochs.is_current(epoch) {
            return None;
        }
        let slot = self.slot.borrow().clone()?;
        let mut value = slot.lock().expect("generation slot mutex poisoned");
        Some(std::mem::take(&mut *value))
    }
}

impl<T> Ticket<T> {
    pub(crate) fn epoch(&self) -> Epoch {
        self.guard.epoch()
    }

    pub(crate) fn is_current(&self) -> bool {
        self.guard.is_current()
    }

    pub(crate) fn deliver(&self, f: impl FnOnce(&mut T)) -> bool {
        if !self.is_current() {
            return false;
        }
        // If begin races this lock, the ticket still holds only its original slot.
        f(&mut self.slot.lock().expect("generation slot mutex poisoned"));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[derive(Clone, Debug)]
    enum GenerationOp {
        Begin,
        Deliver(usize, u32),
        Take(usize),
    }

    #[test]
    fn generation_take_before_any_begin_is_none() {
        assert_eq!(
            Generation::<Vec<u32>>::new().take(Epoch::from_slint(1).unwrap()),
            None
        );
    }

    proptest! {
        #[test]
        fn generation_tickets_match_the_current_slot(
            ops in proptest::collection::vec(
                prop_oneof![
                    Just(GenerationOp::Begin),
                    (0usize..40, any::<u32>()).prop_map(|(index, value)| GenerationOp::Deliver(index, value)),
                    (0usize..40).prop_map(GenerationOp::Take),
                ],
                0..=39,
            ),
        ) {
            let generation = Generation::<Option<u32>>::new();
            let mut tickets = Vec::new();
            let mut latest = None;
            for op in std::iter::once(GenerationOp::Begin).chain(ops) {
                match op {
                    GenerationOp::Begin => {
                        tickets.push(generation.begin());
                        prop_assert_eq!(tickets.last().unwrap().epoch().get(), 1 + tickets.len() as u32);
                        latest = None;
                    }
                    GenerationOp::Deliver(index, value) => {
                        let index = tickets.len() - 1 - index % tickets.len();
                        let current = index + 1 == tickets.len();
                        let mut called = false;
                        let delivered = tickets[index].deliver(|slot| {
                            called = true;
                            *slot = Some(value);
                        });
                        prop_assert_eq!(delivered, current);
                        prop_assert_eq!(called, current);
                        if current {
                            latest = Some(value);
                        }
                    }
                    GenerationOp::Take(index) => {
                        let index = tickets.len() - 1 - index % tickets.len();
                        let epoch = tickets[index].epoch();
                        let current = index + 1 == tickets.len();
                        // The current generation still exists after a take, with an empty slot.
                        let expected = if current { Some(latest.take()) } else { None };
                        prop_assert_eq!(generation.take(epoch), expected);
                        if current {
                            prop_assert_eq!(generation.take(epoch), Some(None));
                        }
                    }
                }
            }
            prop_assert_eq!(generation.take(tickets.last().unwrap().epoch()), Some(latest));
        }
    }

    #[test]
    fn from_slint_rejects_zero_and_negative() {
        for raw in [0, -1, i32::MIN] {
            assert_eq!(Epoch::from_slint(raw), None);
        }
    }

    #[test]
    fn successor_wraps_from_i32_max_to_one() {
        assert_eq!(
            Epoch::from_slint(i32::MAX).unwrap().successor(),
            Epoch::from_slint(1).unwrap()
        );
    }

    #[test]
    fn guard_is_send_and_clone() {
        fn assert_send_and_clone<T: Send + Clone>() {}
        assert_send_and_clone::<EpochGuard>();
    }

    #[test]
    fn ticket_is_send_and_clone() {
        fn assert_send<T: Send>() {}
        fn assert_clone<T: Clone>() {}
        struct NonClone;

        assert_send::<Ticket<Vec<u32>>>();
        assert_clone::<Ticket<Vec<NonClone>>>();
    }

    #[test]
    fn concurrent_delivers_all_land() {
        let generation = Generation::<Vec<u32>>::new();
        let ticket = generation.begin();
        std::thread::scope(|scope| {
            for i in 0..8 {
                let ticket = ticket.clone();
                scope.spawn(move || assert!(ticket.deliver(|values| values.push(i))));
            }
        });
        let mut values = generation.take(ticket.epoch()).expect("current generation");
        values.sort_unstable();
        assert_eq!(values, (0..8).collect::<Vec<_>>());
    }

    mod props {
        use super::*;

        proptest! {
            /// Every positive Slint `int` is a valid epoch and round-trips unchanged.
            #[test]
            fn prop_epoch_crosses_slint_losslessly(raw in 1..=i32::MAX) {
                prop_assert_eq!(Epoch::from_slint(raw).unwrap().to_slint(), raw);
            }

            /// Advancing the counter invalidates earlier guards and makes the latest epoch current.
            #[test]
            fn prop_only_the_latest_guard_is_current(n in 1usize..50) {
                let epochs = EpochCounter::new();
                let guards: Vec<_> = (0..n).map(|_| epochs.advance()).collect();
                for (index, guard) in guards.iter().enumerate() {
                    prop_assert_eq!(guard.is_current(), index + 1 == n);
                }
                prop_assert_eq!(epochs.current().epoch(), guards.last().unwrap().epoch());
            }
        }
    }
}

#[cfg(test)]
mod ui_done_tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    struct HeadlessPlatform;

    impl slint::platform::Platform for HeadlessPlatform {
        fn create_window_adapter(
            &self,
        ) -> Result<std::rc::Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
            use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
            Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
        }
    }

    #[test]
    fn ui_done_checks_epoch_and_window_before_running_body() {
        use slint::ComponentHandle;
        slint::platform::set_platform(Box::new(HeadlessPlatform)).unwrap();
        let ui = ViewerWindow::new().unwrap();
        let count = Arc::new(AtomicUsize::new(0));
        let epochs = EpochCounter::new();
        let stale = epochs.current();
        let current = epochs.advance();
        let make_done = |weak, guard| {
            let count = Arc::clone(&count);
            ui_done(weak, guard, move |_, value| {
                count.fetch_add(value, Relaxed);
            })
        };
        make_done(ui.as_weak(), stale)(1);
        make_done(slint::Weak::default(), current.clone())(1);
        assert_eq!(count.load(Relaxed), 0);
        make_done(ui.as_weak(), current)(2);
        assert_eq!(count.load(Relaxed), 2);
    }
}
