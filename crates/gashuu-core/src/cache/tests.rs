use super::*;
use crate::page_source::PageEntry;
use std::io::Cursor;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

fn get(cache: &ImageCache, i: usize) -> Result<Arc<DecodedImage>, CoreError> {
    if let Some(img) = cache.get_cached(i) {
        return Ok(img);
    }
    cache.dispatch_handle().decode_and_cache(i)
}

fn request(cache: &ImageCache, center: usize, radius: usize) -> PrefetchRequest {
    cache.inner.request_prefetch(center, radius)
}

/// A tiny valid 2x3 PNG so reads decode to a real image.
fn tiny_png() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(2, 3, image::Rgba([7, 7, 7, 255]));
    let mut bytes = Vec::new();
    img.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    bytes
}

/// A `PageSource` that counts `read_bytes` calls (thread-safe) and can be told
/// to return undecodable bytes for one index so a decode failure during
/// prefetch can be exercised deterministically.
struct CountingSource {
    pages: usize,
    reads: Arc<AtomicUsize>,
    fail_index: Option<usize>,
}

impl PageSource for CountingSource {
    fn list_pages(&self) -> Vec<PageEntry> {
        vec![PageEntry { name: "p".into() }; self.pages]
    }
    fn read_bytes(&self, index: usize) -> Result<Vec<u8>, CoreError> {
        if index >= self.pages {
            return Err(CoreError::IndexOutOfRange {
                index,
                len: self.pages,
            });
        }
        self.reads.fetch_add(1, Ordering::SeqCst);
        if Some(index) == self.fail_index {
            Ok(vec![1, 2, 3]) // not a valid image: decode() will fail
        } else {
            Ok(tiny_png())
        }
    }
}

fn counting(pages: usize) -> (Arc<dyn PageSource>, Arc<AtomicUsize>) {
    let reads = Arc::new(AtomicUsize::new(0));
    let src = Arc::new(CountingSource {
        pages,
        reads: Arc::clone(&reads),
        fail_index: None,
    });
    (src, reads)
}

struct HookedSource {
    pages: usize,
    hook: OnceLock<Box<dyn Fn(usize) + Send + Sync>>,
    fail_index: Option<usize>,
}

impl PageSource for HookedSource {
    fn list_pages(&self) -> Vec<PageEntry> {
        vec![PageEntry { name: "p".into() }; self.pages]
    }

    fn read_bytes(&self, index: usize) -> Result<Vec<u8>, CoreError> {
        if let Some(hook) = self.hook.get() {
            hook(index);
        }
        if Some(index) == self.fail_index {
            Ok(vec![1, 2, 3])
        } else {
            Ok(tiny_png())
        }
    }
}

fn hooked(pages: usize) -> Arc<HookedSource> {
    Arc::new(HookedSource {
        pages,
        hook: OnceLock::new(),
        fail_index: None,
    })
}

/// Run one prefetch on a one-thread pool so its tasks run in FIFO queue order.
fn prefetch_on_one_thread(cache: &ImageCache, center: usize, radius: usize) {
    rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap()
        .install(|| {
            cache
                .inner
                .prefetch_blocking(request(cache, center, radius))
        });
}

mod props {
    use super::*;
    use proptest::prelude::*;
    use std::collections::VecDeque;

    #[derive(Clone, Debug)]
    enum LruOp {
        Put(usize, usize),
        Get(usize),
        Remove(usize),
        RetainEven,
    }

    fn lru_op() -> impl Strategy<Value = LruOp> {
        prop_oneof![
            (0usize..8, 0usize..30).prop_map(|(key, pixels)| LruOp::Put(key, pixels)),
            (0usize..8).prop_map(LruOp::Get),
            (0usize..8).prop_map(LruOp::Remove),
            Just(LruOp::RetainEven),
        ]
    }

    proptest! {
        /// A stale insertion preserves every page that is already resident.
        #[test]
        fn prop_stale_insert_never_evicts_a_resident_page(
            capacity in 1usize..=8,
            max_bytes in (1u64..=16).prop_map(|pixels| pixels * 4),
            entries in proptest::collection::btree_map(
                0usize..16, (1usize..=4).prop_map(|pixels| pixels * 4), 0..=8,
            ),
            start_key in 0usize..16,
            new_bytes in (1usize..=4).prop_map(|pixels| pixels * 4),
        ) {
            let mut cache = store(capacity, max_bytes);
            for (key, bytes) in entries {
                cache.put(key, sized_image(bytes));
            }
            let residents: Vec<_> = cache.lru.iter().map(|(&key, _)| key).collect();
            let key = (start_key..16)
                .chain(0..start_key)
                .find(|key| !cache.contains(key))
                .unwrap();
            cache.put_least_recent(key, sized_image(new_bytes));
            for resident in residents {
                prop_assert!(cache.contains(&resident));
            }
        }

        /// Prefetch reads as many neighbours as fit in the shared free slots.
        #[test]
        fn prop_prefetch_reads_at_most_the_free_radius(
            (len, center) in (1usize..=60).prop_flat_map(|len| (Just(len), 0..len)),
            radius in 1usize..=4,
            k in 0usize..=5,
        ) {
            let (source, reads) = counting(len);
            let cache = ImageCache::new(source, CacheConfig::new(50, radius));
            let foreign = 1000..1000 + k;
            cache.inner.in_flight.lock().unwrap().extend(foreign.clone());

            cache.inner.prefetch_blocking(request(&cache, center, radius));

            let neighbours = PrefetchWindow::new(center, radius, len).neighbours();
            prop_assert_eq!(reads.load(Ordering::SeqCst), radius.saturating_sub(k).min(neighbours.len()));
            prop_assert_eq!(&*cache.inner.in_flight.lock().unwrap(), &foreign.collect::<HashSet<_>>());
        }

        /// C2-2: Prefetch visits the in-book neighbours in ascending order.
        /// Replaces `prefetch_range_excludes_center_and_clamps_low`,
        /// `prefetch_range_clamps_high_at_last_page`, `prefetch_range_single_page_is_empty`,
        /// `prefetch_range_empty_source_is_empty`, and `prefetch_range_zero_radius_is_empty`.
        #[test]
        fn prop_prefetch_indices_match_neighbourhood(
            len in 0usize..64,
            center in 0usize..70,
            radius in prop_oneof![0usize..16, Just(usize::MAX)],
        ) {
            let expected: Vec<_> = (0..len)
                .filter(|&index| index != center && index.abs_diff(center) <= radius)
                .collect();
            prop_assert_eq!(PrefetchWindow::new(center, radius, len).neighbours(), expected);
        }

        /// The decode order includes each neighbour once, in non-decreasing distance.
        #[test]
        fn prop_nearest_first_is_a_distance_sorted_permutation_of_neighbours(
            (len, center) in (1usize..64).prop_flat_map(|len| (Just(len), 0..len)),
            radius in prop_oneof![0usize..16, Just(usize::MAX)],
        ) {
            let window = PrefetchWindow::new(center, radius, len);
            let mut order = window.neighbours_nearest_first();
            prop_assert!(order.windows(2).all(|pair| {
                pair[0].abs_diff(center) <= pair[1].abs_diff(center)
            }), "neighbours are out of distance order: {:?}", order);
            order.sort_unstable();
            prop_assert_eq!(order, window.neighbours());
        }

        /// C2-3: Decoded pages follow LRU order and respect the count and byte budgets.
        /// Replaces `retain_drops_matching_keys_and_their_bytes`, `remove_updates_total_bytes`,
        /// `byte_budget_evicts_lru_and_caps_total`, `count_ceiling_never_exceeded_with_byte_budget_slack`,
        /// `count_eviction_keeps_byte_total_in_sync`, and `replacing_existing_key_adjusts_total`.
        #[test]
        fn prop_decoded_lru_matches_model(
            capacity in 1usize..6,
            budget in prop_oneof![0u64..400, Just(u64::MAX)],
            operations in proptest::collection::vec(lru_op(), 0..=60),
        ) {
            let mut cache = store(capacity, budget);
            let budget = u128::from(budget);
            let mut model: VecDeque<(usize, usize)> = VecDeque::new();
            for operation in operations {
                match operation {
                    LruOp::Put(key, pixels) => {
                        let bytes = pixels * 4;
                        cache.put(key, sized_image(bytes));
                        model.retain(|&(resident, _)| resident != key);
                        model.push_front((key, bytes));
                        model.truncate(capacity);
                        while model.len() > 1
                            && model.iter().map(|&(_, bytes)| bytes as u128).sum::<u128>() > budget
                        {
                            model.pop_back();
                        }
                    }
                    LruOp::Get(key) => {
                        let entry = model.iter().position(|&(resident, _)| resident == key)
                            .and_then(|index| model.remove(index));
                        let actual = cache.get(&key).map(|image| image.rgba().len());
                        prop_assert_eq!(actual, entry.map(|(_, bytes)| bytes));
                        if let Some(entry) = entry {
                            model.push_front(entry);
                        }
                    }
                    LruOp::Remove(key) => {
                        let entry = model.iter().position(|&(resident, _)| resident == key)
                            .and_then(|index| model.remove(index));
                        let actual = cache.remove(&key).map(|image| image.rgba().len());
                        prop_assert_eq!(actual, entry.map(|(_, bytes)| bytes));
                    }
                    LruOp::RetainEven => {
                        cache.retain(|key| key % 2 == 0);
                        model.retain(|&(key, _)| key % 2 == 0);
                    }
                }

                let residents: VecDeque<_> = cache.lru.iter()
                    .map(|(&key, image)| (key, image.rgba().len()))
                    .collect();
                let resident_bytes: u128 = residents.iter().map(|&(_, bytes)| bytes as u128).sum();
                prop_assert_eq!(&residents, &model);
                prop_assert_eq!(cache.total_bytes, resident_bytes);
                prop_assert!(residents.len() <= capacity);
                prop_assert!(cache.total_bytes <= budget || residents.len() == 1);
            }
        }
    }
}

// ---- prefetch_indices: pure boundary tests ----

#[test]
fn prefetch_range_in_the_middle() {
    assert_eq!(
        PrefetchWindow::new(5, 3, 10).neighbours(),
        vec![2, 3, 4, 6, 7, 8]
    );
}

#[test]
fn window_neighbours_is_empty_for_an_empty_book() {
    assert!(PrefetchWindow::new(0, 3, 0).neighbours().is_empty());
}

#[test]
fn window_neighbours_clamps_at_both_ends() {
    assert_eq!(PrefetchWindow::new(0, 3, 10).neighbours(), vec![1, 2, 3]);
    assert_eq!(PrefetchWindow::new(9, 3, 10).neighbours(), vec![6, 7, 8]);
    assert_eq!(PrefetchWindow::new(1, 3, 3).neighbours(), vec![0, 2]);
}

#[test]
fn neighbours_nearest_first_orders_by_distance_then_forward() {
    for (center, radius, len, expected) in [
        (5, 3, 100, &[6, 4, 7, 3, 8, 2][..]),
        (0, 3, 10, &[1, 2, 3]),
        (9, 3, 10, &[8, 7, 6]),
        (1, 3, 3, &[2, 0]),
        (0, 3, 0, &[]),
    ] {
        assert_eq!(
            PrefetchWindow::new(center, radius, len).neighbours_nearest_first(),
            expected,
            "center={center}, radius={radius}, len={len}"
        );
    }
}

// ---- cache semantics (radius 0 ⇒ background tasks are inert) ----

#[test]
fn read_raw_returns_source_bytes_without_populating_cache() {
    let (src, _) = counting(1);
    let dispatch = ImageCache::new(src, CacheConfig::new(1, 0)).dispatch_handle();
    assert_eq!(dispatch.read_raw(0).unwrap(), tiny_png());
    assert!(dispatch.cached(0).is_none());
}

#[test]
fn read_raw_propagates_source_index_error() {
    let (src, _) = counting(1);
    let dispatch = ImageCache::new(src, CacheConfig::new(1, 0)).dispatch_handle();
    assert!(matches!(
        dispatch.read_raw(2),
        Err(CoreError::IndexOutOfRange { index: 2, len: 1 })
    ));
}

#[test]
fn insert_decoded_shares_the_cached_arc_and_keeps_the_first_insert() {
    let (src, reads) = counting(1);
    let dispatch = ImageCache::new(src, CacheConfig::new(1, 0)).dispatch_handle();
    let page = DecodedImage::new(vec![1, 2, 3, 4], 1, 1).unwrap();
    let first = dispatch.insert_decoded(0, page.clone());
    let second = dispatch.insert_decoded(0, page);
    assert!(Arc::ptr_eq(&first, &second));
    assert!(Arc::ptr_eq(&first, &dispatch.cached(0).unwrap()));
    assert_eq!(reads.load(Ordering::SeqCst), 0);
}

#[test]
fn hit_returns_same_arc_without_rereading() {
    let (src, reads) = counting(5);
    let cache = ImageCache::new(src, CacheConfig::new(50, 0));
    let a = get(&cache, 0).unwrap();
    assert_eq!(reads.load(Ordering::SeqCst), 1);
    let b = get(&cache, 0).unwrap();
    assert!(Arc::ptr_eq(&a, &b), "a hit must return the cached Arc");
    assert_eq!(reads.load(Ordering::SeqCst), 1, "a hit must not re-read");
}

#[test]
fn get_cached_miss_does_not_read() {
    let (src, reads) = counting(5);
    let cache = ImageCache::new(src, CacheConfig::new(50, 0));
    assert!(cache.get_cached(2).is_none());
    assert_eq!(
        reads.load(Ordering::SeqCst),
        0,
        "a cached miss must not trigger read_bytes"
    );
}

#[test]
fn get_cached_hit_returns_same_arc_after_fill() {
    let (src, reads) = counting(5);
    let cache = ImageCache::new(src, CacheConfig::new(50, 0));
    let a = get(&cache, 1).unwrap();
    assert_eq!(reads.load(Ordering::SeqCst), 1);
    let b = cache.get_cached(1).unwrap();
    assert!(Arc::ptr_eq(&a, &b), "cached hit must return the same Arc");
    assert_eq!(reads.load(Ordering::SeqCst), 1);
}

#[test]
fn dispatch_decode_and_cache_stores_then_get_cached_hits() {
    let (src, reads) = counting(5);
    let cache = ImageCache::new(src, CacheConfig::new(50, 0));
    let dispatch = cache.dispatch_handle();
    let a = dispatch.decode_and_cache(3).unwrap();
    assert_eq!(reads.load(Ordering::SeqCst), 1);
    let b = cache.get_cached(3).unwrap();
    assert!(
        Arc::ptr_eq(&a, &b),
        "dispatch must populate the shared cache"
    );
    assert_eq!(reads.load(Ordering::SeqCst), 1);
}

#[test]
fn slow_foreground_decode_does_not_outrank_a_newer_request() {
    let source = hooked(6);
    let cache = ImageCache::new(source.clone(), CacheConfig::new(4, 1));
    for index in [0, 4, 5] {
        cache.inner.cache_decoded(index, sized_image(4));
    }

    let inner = Arc::downgrade(&cache.inner);
    let newer_generation = Arc::new(OnceLock::new());
    let recorded = Arc::clone(&newer_generation);
    assert!(source
        .hook
        .set(Box::new(move |index| {
            if index == 1 {
                let inner = inner.upgrade().unwrap();
                let newer = inner.request_prefetch(5, 1);
                recorded.set(newer.generation).unwrap();
                inner.prefetch_blocking(newer);
            }
        }))
        .is_ok());

    // The scoped pool joins its worker after the spawned prefetch completes.
    rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build_scoped(
            |worker| worker.run(),
            |pool| pool.install(|| cache.dispatch_handle().decode_and_cache(1).unwrap()),
        )
        .unwrap();

    let latest = cache.inner.latest_request.load(Ordering::SeqCst);
    let displayed_page_cached = cache.inner.cache.lock().unwrap().contains(&4);
    assert_eq!(
        (latest, displayed_page_cached),
        (*newer_generation.get().unwrap(), true)
    );
}

#[test]
fn miss_reads_and_decodes() {
    let (src, reads) = counting(5);
    let cache = ImageCache::new(src, CacheConfig::new(50, 0));
    let img = get(&cache, 2).unwrap();
    assert_eq!((img.width(), img.height()), (2, 3));
    assert_eq!(reads.load(Ordering::SeqCst), 1);
}

#[test]
fn lru_evicts_oldest_over_capacity() {
    let (src, reads) = counting(5);
    let cache = ImageCache::new(src, CacheConfig::new(2, 0)); // capacity 2
    get(&cache, 0).unwrap();
    get(&cache, 1).unwrap();
    get(&cache, 2).unwrap(); // evicts 0 (least recently used)
    assert_eq!(reads.load(Ordering::SeqCst), 3);
    // 0 was evicted ⇒ a fresh read.
    get(&cache, 0).unwrap();
    assert_eq!(reads.load(Ordering::SeqCst), 4);
    // 2 is still cached ⇒ no new read.
    get(&cache, 2).unwrap();
    assert_eq!(reads.load(Ordering::SeqCst), 4);
}

#[test]
fn lru_hit_promotes_entry_and_evicts_true_lru() {
    // Distinguishes LRU from FIFO: a hit on 0 must promote it so a later miss
    // evicts 1 (the true LRU), not 0.
    let (src, reads) = counting(5);
    let cache = ImageCache::new(src, CacheConfig::new(2, 0)); // capacity 2, no prefetch
    get(&cache, 0).unwrap(); // [0]
    get(&cache, 1).unwrap(); // [0(lru), 1(mru)]
    get(&cache, 0).unwrap(); // hit: promotes 0 -> [1(lru), 0(mru)]
    assert_eq!(reads.load(Ordering::SeqCst), 2, "a hit must not re-read");
    get(&cache, 2).unwrap(); // miss: evicts 1 (true LRU), keeps 0
    assert_eq!(reads.load(Ordering::SeqCst), 3);
    get(&cache, 0).unwrap(); // still cached as MRU -> no read
    assert_eq!(
        reads.load(Ordering::SeqCst),
        3,
        "promoted entry must survive"
    );
    get(&cache, 1).unwrap(); // evicted -> fresh read
    assert_eq!(
        reads.load(Ordering::SeqCst),
        4,
        "true LRU must have been evicted"
    );
}

#[test]
fn cache_capacity_follows_the_config_floor() {
    let (src, _reads) = counting(5);
    let config = CacheConfig::new(0, 0);
    let cache = ImageCache::new(src, config);
    for i in 0..5 {
        get(&cache, i).unwrap();
    }
    assert_eq!(
        cache.inner.cache.lock().unwrap().lru.len(),
        config.capacity()
    );
    assert!(config.capacity() >= 1);
}

#[test]
fn prefetch_skips_pages_already_in_flight() {
    // Exercises the `!in_flight.contains(i)` filter branch in isolation:
    // pages already marked in-flight by another batch are not re-read.
    let (src, reads) = counting(10);
    let cache = ImageCache::new(src, CacheConfig::new(50, 3));
    {
        let mut in_flight = cache.inner.in_flight.lock().unwrap();
        in_flight.insert(1);
        in_flight.insert(2);
    }
    cache.inner.prefetch_blocking(request(&cache, 0, 3)); // candidates 1,2,3 -> only 3 is fetched
    assert_eq!(
        reads.load(Ordering::SeqCst),
        1,
        "only the not-in-flight page is read"
    );
    let in_flight = cache.inner.in_flight.lock().unwrap();
    assert!(
        in_flight.contains(&1) && in_flight.contains(&2),
        "pre-existing in-flight markers from another batch are left untouched"
    );
    assert!(
        !in_flight.contains(&3),
        "this batch's own marker is cleared on return"
    );
}

#[test]
fn capacity_is_never_exceeded() {
    let (src, _reads) = counting(10);
    let cache = ImageCache::new(src, CacheConfig::new(3, 0));
    for i in 0..10 {
        get(&cache, i).unwrap();
    }
    assert!(cache.inner.cache.lock().unwrap().lru.len() <= 3);
}

// ---- prefetch: synchronous core, deterministic ----

#[test]
fn stale_prefetch_completion_keeps_the_displayed_spread() {
    let (source, _) = counting(6);
    let cache = ImageCache::new(source, CacheConfig::new(4, 1));
    for index in [1, 0, 5, 4] {
        cache.inner.cache_decoded(index, sized_image(4));
    }
    let stale = request(&cache, 1, 1);
    let current = request(&cache, 4, 1);
    cache.inner.insert_prefetched(stale, 2, sized_image(4));
    cache.inner.insert_prefetched(current, 3, sized_image(4));

    let store = cache.inner.cache.lock().unwrap();
    for index in [3, 4, 5, 0] {
        assert!(store.contains(&index), "page {index} should remain cached");
    }
    assert!(!store.contains(&2));
}

#[test]
fn stale_prefetch_page_enters_at_the_lru_end() {
    let (source, _) = counting(10);
    let cache = ImageCache::new(source, CacheConfig::new(8, 1));
    cache.inner.cache_decoded(0, sized_image(4));
    cache.inner.cache_decoded(1, sized_image(4));
    let stale = request(&cache, 1, 1);
    let current = request(&cache, 4, 1);
    cache.inner.cache_decoded(4, sized_image(4));

    for (request, index) in [(stale, 2), (current, 5)] {
        cache
            .inner
            .insert_prefetched(request, index, sized_image(4));
        let store = cache.inner.cache.lock().unwrap();
        assert_eq!(store.lru.peek_lru().map(|(&key, _)| key), Some(2));
        assert_eq!(store.lru.iter().next().map(|(&key, _)| key), Some(4));
    }
}

#[test]
fn stale_request_reserves_and_reads_nothing() {
    let (source, reads) = counting(10);
    let cache = ImageCache::new(source, CacheConfig::new(50, 3));
    let stale = request(&cache, 0, 3);
    let _current = request(&cache, 5, 3);

    cache.inner.prefetch_blocking(stale);

    assert_eq!(reads.load(Ordering::SeqCst), 0);
    assert!(cache.inner.in_flight.lock().unwrap().is_empty());
    assert!(cache.inner.cache.lock().unwrap().lru.is_empty());
}

#[test]
fn stale_request_with_resident_pages_promotes_nothing() {
    let (source, reads) = counting(10);
    let cache = ImageCache::new(source, CacheConfig::new(50, 3));
    for index in [0, 1, 5] {
        cache.inner.cache_decoded(index, sized_image(4));
    }
    let stale = request(&cache, 0, 3);
    let _current = request(&cache, 5, 3);

    cache.inner.prefetch_blocking(stale);

    assert_eq!(reads.load(Ordering::SeqCst), 0);
    assert!(cache.inner.in_flight.lock().unwrap().is_empty());
    let store = cache.inner.cache.lock().unwrap();
    let order: Vec<_> = store.lru.iter().map(|(&index, _)| index).collect();
    assert_eq!(order, [5, 1, 0]);
}

#[test]
fn prefetch_reserves_at_most_the_radius() {
    let source = hooked(100);
    let cache = ImageCache::new(source.clone(), CacheConfig::new(8, 3));
    let reads = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&reads);
    assert!(source
        .hook
        .set(Box::new(move |index| recorded.lock().unwrap().push(index)))
        .is_ok());

    prefetch_on_one_thread(&cache, 50, 3);

    assert_eq!(*reads.lock().unwrap(), [51, 49, 52]);
}

#[test]
fn overlapping_prefetch_shares_the_radius() {
    let source = hooked(100);
    let cache = ImageCache::new(source.clone(), CacheConfig::new(8, 3));
    let inner = Arc::downgrade(&cache.inner);
    let observations = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&observations);
    assert!(source
        .hook
        .set(Box::new(move |index| {
            let inner = inner.upgrade().unwrap();
            let reserved = inner.in_flight.lock().unwrap().len();
            let first_read = {
                let mut observations = recorded.lock().unwrap();
                observations.push((index, reserved));
                observations.len() == 1
            };
            if first_read {
                inner.prefetch_blocking(inner.request_prefetch(9, 3));
            }
        }))
        .is_ok());

    prefetch_on_one_thread(&cache, 5, 3);

    let observations = observations.lock().unwrap();
    let reads: Vec<_> = observations.iter().map(|&(index, _)| index).collect();
    assert_eq!(reads, [6, 4, 7]);
    assert_eq!(
        observations.iter().map(|&(_, reserved)| reserved).max(),
        Some(3)
    );
}

#[test]
fn finished_task_frees_its_reservation() {
    let source = hooked(100);
    let cache = ImageCache::new(source.clone(), CacheConfig::new(8, 3));
    let inner = Arc::downgrade(&cache.inner);
    let reads = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&reads);
    assert!(source
        .hook
        .set(Box::new(move |index| {
            recorded.lock().unwrap().push(index);
            if index == 4 {
                assert!(!inner
                    .upgrade()
                    .unwrap()
                    .in_flight
                    .lock()
                    .unwrap()
                    .contains(&6));
            }
        }))
        .is_ok());

    prefetch_on_one_thread(&cache, 5, 3);

    assert_eq!(*reads.lock().unwrap(), [6, 4, 7]);
}

#[test]
fn failed_task_frees_its_reservation() {
    let mut source = hooked(100);
    Arc::get_mut(&mut source).unwrap().fail_index = Some(6);
    let cache = ImageCache::new(source.clone(), CacheConfig::new(8, 3));
    let inner = Arc::downgrade(&cache.inner);
    assert!(source
        .hook
        .set(Box::new(move |index| {
            if index == 4 {
                let inner = inner.upgrade().unwrap();
                let reserved = inner.in_flight.lock().unwrap().contains(&6);
                assert!(!reserved, "page 6's reservation should be released");
            }
        }))
        .is_ok());

    prefetch_on_one_thread(&cache, 5, 3);

    assert!(cache.get_cached(6).is_none());
}

#[test]
fn finished_task_reservation_reused_by_a_newer_request_survives_the_old_guard() {
    let mut source = hooked(100);
    Arc::get_mut(&mut source).unwrap().fail_index = Some(6);
    let cache = ImageCache::new(source.clone(), CacheConfig::new(8, 3));
    let inner = Arc::downgrade(&cache.inner);
    assert!(source
        .hook
        .set(Box::new(move |index| {
            if index == 4 {
                // Simulate a newer request reserving page 6 after its task failed.
                let inserted = inner.upgrade().unwrap().in_flight.lock().unwrap().insert(6);
                assert!(inserted);
            }
        }))
        .is_ok());

    prefetch_on_one_thread(&cache, 5, 3);

    assert_eq!(*cache.inner.in_flight.lock().unwrap(), HashSet::from([6]));
}

#[test]
fn panicking_prefetch_task_leaves_no_reservation() {
    let source = hooked(100);
    let cache = ImageCache::new(source.clone(), CacheConfig::new(8, 3));
    assert!(source
        .hook
        .set(Box::new(|index| {
            assert_ne!(index, 4, "page 4 read panicked");
        }))
        .is_ok());

    let result = catch_unwind(AssertUnwindSafe(|| prefetch_on_one_thread(&cache, 5, 3)));

    assert!(result.is_err());
    assert!(cache.inner.in_flight.lock().unwrap().is_empty());
}

#[test]
fn prefetch_reads_pages_nearest_first() {
    let source = hooked(100);
    let cache = ImageCache::new(source.clone(), CacheConfig::new(8, 3));
    let reads = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&reads);
    assert!(source
        .hook
        .set(Box::new(move |index| recorded.lock().unwrap().push(index)))
        .is_ok());

    prefetch_on_one_thread(&cache, 5, 3);

    assert_eq!(*reads.lock().unwrap(), [6, 4, 7]);
}

#[test]
fn prefetched_page_is_cached_before_the_next_page_is_read() {
    let source = hooked(100);
    let cache = ImageCache::new(source.clone(), CacheConfig::new(8, 3));
    let inner = Arc::downgrade(&cache.inner);
    let reads = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&reads);
    assert!(source
        .hook
        .set(Box::new(move |index| {
            let mut reads = recorded.lock().unwrap();
            let previous_is_cached = reads.last().map(|&(previous, _)| {
                inner
                    .upgrade()
                    .unwrap()
                    .cache
                    .lock()
                    .unwrap()
                    .contains(&previous)
            });
            reads.push((index, previous_is_cached));
        }))
        .is_ok());

    prefetch_on_one_thread(&cache, 5, 3);

    let observations: Vec<_> = reads
        .lock()
        .unwrap()
        .iter()
        .map(|&(_, cached)| cached)
        .collect();
    assert_eq!(observations, [None, Some(true), Some(true)]);
}

#[test]
fn prefetch_keeps_the_center_most_recently_used() {
    let (source, _) = counting(100);
    let cache = ImageCache::new(source, CacheConfig::new(8, 3));
    let dispatch = cache.dispatch_handle();
    dispatch.insert_decoded(5, decode(&tiny_png()).unwrap());
    cache.inner.prefetch_blocking(request(&cache, 5, 3));
    assert_eq!(cache.inner.cache.lock().unwrap().lru.len(), 4);

    for index in [0, 1, 10, 11, 12] {
        dispatch.insert_decoded(index, decode(&tiny_png()).unwrap());
    }

    let store = cache.inner.cache.lock().unwrap();
    assert!(store.contains(&5));
    assert!(!store.contains(&7));
}

#[test]
fn prefetch_does_not_replace_a_page_cached_during_the_decode() {
    let source = hooked(100);
    let cache = ImageCache::new(source.clone(), CacheConfig::new(8, 0));
    let dispatch = Arc::new(cache.dispatch_handle());
    let dispatch_for_hook = Arc::downgrade(&dispatch);
    let inserted = Arc::new(OnceLock::new());
    let recorded = Arc::clone(&inserted);
    assert!(source
        .hook
        .set(Box::new(move |index| {
            if index == 6 {
                let page = DecodedImage::new(vec![1, 2, 3, 4], 1, 1).unwrap();
                let image = dispatch_for_hook
                    .upgrade()
                    .unwrap()
                    .insert_decoded(index, page);
                assert!(recorded.set(image).is_ok());
            }
        }))
        .is_ok());

    cache.inner.prefetch_blocking(request(&cache, 5, 3));

    assert!(Arc::ptr_eq(
        &cache.get_cached(6).unwrap(),
        inserted.get().unwrap()
    ));
}

#[test]
fn prefetch_keeps_an_already_cached_next_page() {
    let (src, _) = counting(12);
    let cache = ImageCache::new(src, CacheConfig::new(6, 2));
    let visit = |center| {
        cache.inner.cache_decoded(center, sized_image(4));
        cache.inner.prefetch_blocking(request(&cache, center, 2));
    };

    visit(5);
    assert!(cache.inner.cache.lock().unwrap().contains(&4));
    visit(3);
    let cache = cache.inner.cache.lock().unwrap();
    assert!(cache.contains(&4));
    let window: Vec<_> = cache.lru.iter().map(|(&key, _)| key).collect();
    assert_eq!(window, [3, 4, 2, 5, 1, 6]);
}

#[test]
fn prefetch_warms_neighbours_in_range() {
    let (src, reads) = counting(10);
    let cache = ImageCache::new(src, CacheConfig::new(50, 3));
    cache.inner.prefetch_blocking(request(&cache, 0, 3)); // warms 1, 2, 3
    assert_eq!(reads.load(Ordering::SeqCst), 3);
    let guard = cache.inner.cache.lock().unwrap();
    assert!(guard.contains(&1));
    assert!(guard.contains(&3));
    assert!(!guard.contains(&4), "page 4 is outside the radius");
}

#[test]
fn prefetch_skips_cached_and_clears_in_flight() {
    let (src, reads) = counting(10);
    let cache = ImageCache::new(src, CacheConfig::new(50, 3));
    cache.inner.prefetch_blocking(request(&cache, 0, 3)); // reads 1, 2, 3
    assert_eq!(reads.load(Ordering::SeqCst), 3);
    cache.inner.prefetch_blocking(request(&cache, 0, 3)); // all cached ⇒ no new reads
    assert_eq!(reads.load(Ordering::SeqCst), 3);
    assert!(cache.inner.in_flight.lock().unwrap().is_empty());
}

#[test]
fn prefetch_decode_failure_is_uncached_and_get_surfaces_error() {
    let reads = Arc::new(AtomicUsize::new(0));
    let src = Arc::new(CountingSource {
        pages: 10,
        reads: Arc::clone(&reads),
        fail_index: Some(2),
    }) as Arc<dyn PageSource>;
    let cache = ImageCache::new(src, CacheConfig::new(50, 3));
    cache.inner.prefetch_blocking(request(&cache, 0, 3)); // reads 1, 2, 3; page 2 fails to decode
    assert!(
        !cache.inner.cache.lock().unwrap().contains(&2),
        "a failed decode must not be cached"
    );
    assert!(
        cache.inner.in_flight.lock().unwrap().is_empty(),
        "in-flight must be cleared even on failure"
    );
    // Requesting page 2 directly re-reads and surfaces the real decode error.
    assert!(get(&cache, 2).is_err());
}

// ---- PageStore: byte-budget eviction (unit, exact byte sizes) ----

/// A decoded image whose RGBA buffer is exactly `bytes` long (`bytes` must be
/// a multiple of 4). Laid out as a 1-row image so the size is precise.
fn sized_image(bytes: usize) -> Arc<DecodedImage> {
    assert_eq!(bytes % 4, 0, "RGBA buffer length must be a multiple of 4");
    let width = (bytes / 4) as u32;
    Arc::new(DecodedImage::new(vec![0u8; bytes], width, 1).unwrap())
}

type PageStore = DecodedLru<usize>;

fn store(capacity: usize, max_bytes: u64) -> PageStore {
    PageStore::new(NonZeroUsize::new(capacity).unwrap(), max_bytes)
}

#[test]
fn put_least_recent_drops_the_page_when_the_count_is_full() {
    let mut cache = store(2, u64::MAX);
    cache.put(1, sized_image(4));
    cache.put(2, sized_image(4));

    assert!(!cache.put_least_recent(3, sized_image(4)));
    assert!(cache.contains(&1));
    assert!(cache.contains(&2));
}

#[test]
fn put_least_recent_evicts_only_itself_over_the_byte_budget() {
    let mut cache = store(4, 12);
    cache.put(1, sized_image(4));
    cache.put(2, sized_image(4));

    assert!(!cache.put_least_recent(3, sized_image(8)));
    assert!(cache.contains(&1));
    assert!(cache.contains(&2));
    assert_eq!(cache.total_bytes, 8);
}

#[test]
fn put_least_recent_keeps_an_existing_entry() {
    let mut cache = store(2, u64::MAX);
    let original = sized_image(4);
    cache.put(1, Arc::clone(&original));

    assert!(!cache.put_least_recent(1, sized_image(8)));
    assert!(Arc::ptr_eq(cache.get(&1).unwrap(), &original));
}

#[test]
fn promote_window_orders_center_then_nearest_neighbours() {
    let mut lru = store(7, u64::MAX);
    for key in 0..=6 {
        lru.put(key, sized_image(4));
    }

    PrefetchWindow::new(3, 2, 7).promote_in(&mut lru);
    let order: Vec<_> = lru.lru.iter().map(|(&key, _)| key).collect();
    assert_eq!(order, [3, 4, 2, 5, 1, 6, 0]);

    lru.put(7, sized_image(4));
    lru.put(8, sized_image(4));
    assert!((1..=5).all(|key| lru.contains(&key)));
    assert!(!lru.contains(&0));
    assert!(!lru.contains(&6));

    lru.put(9, sized_image(4));
    assert!(!lru.contains(&1));
    assert!((2..=5).all(|key| lru.contains(&key)));
}

#[test]
fn decoded_lru_promote_reports_presence() {
    let mut lru = store(2, u64::MAX);
    lru.put(0, sized_image(4));
    lru.put(1, sized_image(4));

    assert!(!lru.promote(&9));
    assert!(lru.promote(&0));
    lru.put(2, sized_image(4));

    assert!(lru.contains(&0));
    assert!(!lru.contains(&1));
}

#[test]
fn byte_budget_keeps_single_oversized_page_as_floor() {
    // A lone page larger than the budget is still cached (the floor).
    let mut s = store(50, 100);
    s.put(0, sized_image(400)); // 400 > 100 but len would drop to 0 -> kept
    assert_eq!(s.lru.len(), 1, "at least one entry is always retained");
    assert!(s.contains(&0));
    assert_eq!(s.total_bytes, 400);
}

// ---- ImageCache: byte budget wired through the real decode path ----

/// A `PageSource` returning a precomputed PNG that decodes to a large RGBA
/// buffer, so the byte budget (clamped floor 64 MiB) can be exercised.
struct LargeSource {
    pages: usize,
    bytes: Vec<u8>,
    reads: Arc<AtomicUsize>,
}

impl PageSource for LargeSource {
    fn list_pages(&self) -> Vec<PageEntry> {
        vec![PageEntry { name: "p".into() }; self.pages]
    }
    fn read_bytes(&self, index: usize) -> Result<Vec<u8>, CoreError> {
        if index >= self.pages {
            return Err(CoreError::IndexOutOfRange {
                index,
                len: self.pages,
            });
        }
        self.reads.fetch_add(1, Ordering::SeqCst);
        Ok(self.bytes.clone())
    }
}

#[test]
fn byte_budget_evicts_through_the_cache() {
    // A 2048x2048 page decodes to 16 MiB; with the minimum 64 MiB budget,
    // four pages fit exactly and the fifth forces an eviction.
    let img = image::RgbaImage::from_pixel(2048, 2048, image::Rgba([3, 3, 3, 255]));
    let mut bytes = Vec::new();
    img.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    let reads = Arc::new(AtomicUsize::new(0));
    let src = Arc::new(LargeSource {
        pages: 5,
        bytes,
        reads: Arc::clone(&reads),
    }) as Arc<dyn PageSource>;
    // radius 0 keeps prefetch inert; with_max_bytes clamps to MIN_MAX_BYTES (64 MiB).
    let cache = ImageCache::new(src, CacheConfig::new(50, 0).with_max_bytes(0));

    for i in 0..5 {
        get(&cache, i).unwrap();
    }
    assert_eq!(reads.load(Ordering::SeqCst), 5);

    {
        let store = cache.inner.cache.lock().unwrap();
        assert!(
            store.total_bytes as u64 <= 64 * 1024 * 1024,
            "resident bytes must stay within the budget"
        );
        assert!(store.contains(&4), "the most-recent page is retained");
        assert!(!store.contains(&0), "the oldest page was evicted by bytes");
    }

    // Page 0 was evicted -> a fresh read; page 4 is still cached -> no read.
    get(&cache, 0).unwrap();
    assert_eq!(reads.load(Ordering::SeqCst), 6);
    get(&cache, 4).unwrap();
    assert_eq!(reads.load(Ordering::SeqCst), 6);
}
