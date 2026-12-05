use std::sync::OnceLock;

/// Upper bound of concurrent background jobs, and so of concurrent
/// full-resolution decodes made for covers and thumbnails.
pub(super) const MAX_BACKGROUND_THREADS: usize = 4;

/// Name prefix of background worker threads ("gashuu-bg-0", ...).
pub(super) const BACKGROUND_THREAD_PREFIX: &str = "gashuu-bg-";

static BACKGROUND_POOL: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();

/// Background pool size for a machine with `available` logical cores:
/// half the cores, at least 1, at most `MAX_BACKGROUND_THREADS`.
pub(super) fn background_threads(available: usize) -> usize {
    (available / 2).clamp(1, MAX_BACKGROUND_THREADS)
}

/// Run `job` on the global rayon pool.
pub(super) fn spawn_foreground(job: impl FnOnce() + Send + 'static) {
    rayon::spawn(job);
}

/// Run `job` on the bounded background pool.
pub(super) fn spawn_background(job: impl FnOnce() + Send + 'static) {
    let pool = BACKGROUND_POOL.get_or_init(|| {
        let available = std::thread::available_parallelism().map_or(1, |cores| cores.get());
        match rayon::ThreadPoolBuilder::new()
            .num_threads(background_threads(available))
            .thread_name(|i| format!("{BACKGROUND_THREAD_PREFIX}{i}"))
            .build()
        {
            Ok(pool) => Some(pool),
            Err(error) => {
                tracing::warn!(%error, "could not build background pool, using the global rayon pool");
                None
            }
        }
    });

    match pool {
        Some(pool) => pool.spawn(job),
        None => spawn_foreground(job),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn background_threads_is_half_the_cores_within_bounds() {
        for (available, expected) in [
            (0, 1),
            (1, 1),
            (2, 1),
            (3, 1),
            (4, 2),
            (7, 3),
            (8, 4),
            (18, 4),
            (64, 4),
        ] {
            assert_eq!(background_threads(available), expected, "{available} cores");
        }
    }

    #[test]
    fn spawn_background_runs_on_a_named_background_thread() {
        let (tx, rx) = mpsc::channel();
        spawn_background(move || {
            tx.send(std::thread::current().name().map(str::to_owned))
                .unwrap()
        });
        let name = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(
            name.as_deref()
                .is_some_and(|name| name.starts_with(BACKGROUND_THREAD_PREFIX)),
            "worker thread: {name:?}"
        );
    }

    #[test]
    fn spawn_foreground_does_not_run_on_a_background_thread() {
        let (tx, rx) = mpsc::channel();
        spawn_foreground(move || {
            tx.send(std::thread::current().name().map(str::to_owned))
                .unwrap()
        });
        let name = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(
            !name
                .as_deref()
                .is_some_and(|name| name.starts_with(BACKGROUND_THREAD_PREFIX)),
            "worker thread: {name:?}"
        );
    }

    #[test]
    fn spawn_background_runs_every_job() {
        let (tx, rx) = mpsc::channel();
        for index in 0..32 {
            let tx = tx.clone();
            spawn_background(move || tx.send(index).unwrap());
        }
        let mut received: Vec<_> = (0..32)
            .map(|_| rx.recv_timeout(Duration::from_secs(5)).unwrap())
            .collect();
        received.sort_unstable();
        assert_eq!(received, (0..32).collect::<Vec<_>>());
    }
}
