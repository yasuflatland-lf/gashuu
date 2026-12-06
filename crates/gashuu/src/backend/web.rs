use super::web_client::{Delivery, Effects, Outgoing, Ready, WebClient};
use super::{
    BackendError, BookBackend, BookImporter, CancelPending, CountResult, DiscardUpload, Done,
    ImageResult, ImportedBook, OpenedBook, SessionId, SpreadPages,
};
use crate::picker::{web::take_file, UploadHandle};
use gashuu_core::{ArchivePolicy, BookId, CacheConfig, DecodedImage};
use js_sys::{Array, Object, Reflect, Uint8Array};
use std::cell::{OnceCell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{ErrorEvent, File, MessageEvent, Url, Worker, WorkerOptions};

const LOADER: &str = "gashuu-worker_loader.js";
const STARTUP_TIMEOUT_MS: i32 = 15_000;

pub(crate) struct WorkerBackend {
    client: RefCell<WebClient<File>>,
    worker: Worker,
    _onmessage: Closure<dyn Fn(MessageEvent)>,
    _onerror: Closure<dyn Fn(ErrorEvent)>,
}

impl WorkerBackend {
    fn new() -> Result<Rc<Self>, BackendError> {
        let startup_error = |detail: String| {
            tracing::error!(%detail, "could not start web worker");
            BackendError::WorkerUnavailable
        };
        let window = web_sys::window().ok_or_else(|| startup_error("window unavailable".into()))?;
        let storage = window.navigator().storage();
        if !Reflect::get(&storage, &"getDirectory".into()).is_ok_and(|method| method.is_function())
        {
            return Err(BackendError::StorageUnavailable);
        }
        let document = window
            .document()
            .ok_or_else(|| startup_error("document unavailable".into()))?;
        let base = document
            .base_uri()
            .map_err(|e| startup_error(js_error(e)))?
            .ok_or_else(|| startup_error("document base URI unavailable".into()))?;
        let url = Url::new_with_base(LOADER, &base).map_err(|e| startup_error(js_error(e)))?;
        // The Trunk loader uses importScripts and must run as a classic Worker.
        let worker = Worker::new_with_options(&url.href(), &WorkerOptions::new())
            .map_err(|e| startup_error(js_error(e)))?;
        let backend = Rc::new_cyclic(|backend: &Weak<Self>| {
            let weak = backend.clone();
            let onmessage = Closure::new(move |event: MessageEvent| {
                if let Some(backend) = weak.upgrade() {
                    match read_envelope(&event.data()) {
                        Ok((text, images)) => {
                            backend.dispatch(|client| client.on_message(&text, images));
                            backend.dispatch(|client| (client.after_delivery(), vec![]));
                        }
                        Err(detail) => backend.failed(&detail),
                    }
                }
            });
            let weak = backend.clone();
            let onerror = Closure::new(move |event: ErrorEvent| {
                if let Some(backend) = weak.upgrade() {
                    event.prevent_default();
                    backend.failed(&event.message());
                }
            });
            worker.set_onmessage(Some(onmessage.as_ref().unchecked_ref()));
            worker.set_onerror(Some(onerror.as_ref().unchecked_ref()));
            Self {
                client: RefCell::new(WebClient::new()),
                worker,
                _onmessage: onmessage,
                _onerror: onerror,
            }
        });
        let weak = Rc::downgrade(&backend);
        let timeout = Closure::once_aborting(move || {
            if let Some(backend) = weak.upgrade() {
                let deliveries = backend
                    .client
                    .borrow_mut()
                    .fail_if_starting("web worker did not become ready");
                if let Some(deliveries) = deliveries {
                    backend.finish_failure(deliveries);
                }
            }
        });
        window
            .set_timeout_with_callback_and_timeout_and_arguments_0(
                timeout.as_ref().unchecked_ref(),
                STARTUP_TIMEOUT_MS,
            )
            .map_err(|e| startup_error(js_error(e)))?;
        timeout.forget();
        Ok(backend)
    }

    fn dispatch(&self, f: impl FnOnce(&mut WebClient<File>) -> Effects<File>) {
        let (outgoing, deliveries) = f(&mut self.client.borrow_mut());
        for Outgoing(text, file) in outgoing {
            let envelope = Object::new();
            // A fresh object accepts the field and carries no pixel buffers on requests.
            Reflect::set(&envelope, &"m".into(), &text.into()).expect("set worker metadata");
            if let Some(file) = file {
                Reflect::set(&envelope, &"f".into(), &file).expect("set worker upload");
            }
            if let Err(error) = self.worker.post_message(&envelope) {
                self.failed(&js_error(error));
                break;
            }
        }
        self.deliver(deliveries);
    }

    fn failed(&self, detail: &str) {
        let deliveries = self.client.borrow_mut().on_worker_failed(detail);
        self.finish_failure(deliveries);
    }

    fn finish_failure(&self, deliveries: Vec<Delivery>) {
        self.worker.terminate();
        self.deliver(deliveries);
    }

    fn deliver(&self, deliveries: Vec<Delivery>) {
        for delivery in deliveries {
            match delivery {
                Delivery::Now(ready) => self.run(ready),
                Delivery::Deferred(ready) => {
                    if let Err(error) = slint::invoke_from_event_loop(move || {
                        if let Ok(backend) = shared() {
                            backend.run(ready);
                        }
                    }) {
                        tracing::debug!(%error, "dropped backend result; event loop gone");
                    }
                }
            }
        }
    }

    fn run(&self, ready: Ready) {
        let callback = ready.into_callback(&self.client.borrow());
        if let Some(callback) = callback {
            callback();
        }
    }
}

impl Drop for WorkerBackend {
    fn drop(&mut self) {
        self.worker.set_onmessage(None);
        self.worker.set_onerror(None);
        self.worker.terminate();
    }
}

fn read_envelope(envelope: &JsValue) -> Result<(String, Vec<Vec<u8>>), String> {
    let text = Reflect::get(envelope, &"m".into())
        .map_err(js_error)?
        .as_string()
        .ok_or("worker envelope is missing metadata")?;
    let buffers = Reflect::get(envelope, &"b".into()).map_err(js_error)?;
    let images = if buffers.is_undefined() {
        Vec::new()
    } else {
        let buffers: Array = buffers.dyn_into().map_err(js_error)?;
        buffers
            .iter()
            .map(|value| {
                // Keep slot alignment for invalid buffers so unpack reports a per-slot error.
                value
                    .dyn_into::<Uint8Array>()
                    .map_or_else(|_| Vec::new(), |bytes| bytes.to_vec())
            })
            .collect()
    };
    Ok((text, images))
}

pub(crate) fn clear_covers() {
    if let Ok(backend) = shared() {
        backend.dispatch(|client| (client.clear_covers(), Vec::new()));
    }
}

pub(crate) fn prune_covers(max_bytes: u64) {
    if let Ok(backend) = shared() {
        backend.dispatch(|client| (client.prune_covers(max_bytes), Vec::new()));
    }
}

fn js_error(error: JsValue) -> String {
    error.as_string().unwrap_or_else(|| format!("{error:?}"))
}

pub(crate) fn shared() -> Result<Rc<WorkerBackend>, BackendError> {
    thread_local! {
        static BACKEND: OnceCell<Result<Rc<WorkerBackend>, BackendError>> = const { OnceCell::new() };
    }
    BACKEND.with(|backend| backend.get_or_init(WorkerBackend::new).clone())
}

// WorkerRequest excludes the desktop archive policy because the worker always rejects RAR/CBR.
impl BookBackend for WorkerBackend {
    fn open(
        &self,
        id: &BookId,
        _policy: ArchivePolicy,
        cache: CacheConfig,
        done: Done<Result<OpenedBook, BackendError>>,
    ) {
        self.dispatch(|client| client.open(id, cache, done));
    }

    fn close(&self, session: SessionId) {
        self.dispatch(|client| (client.close(session), Vec::new()));
    }

    fn cached_page(&self, session: SessionId, index: usize) -> Option<Arc<DecodedImage>> {
        self.client.borrow_mut().cached_page(session, index)
    }

    fn decode_spread(
        &self,
        session: SessionId,
        leading: usize,
        trailing: Option<usize>,
        done: Done<SpreadPages>,
    ) {
        self.dispatch(|client| client.decode_spread(session, leading, trailing, done));
    }

    fn thumbnail(&self, session: SessionId, index: usize, max_side: u32, done: Done<ImageResult>) {
        self.dispatch(|client| client.thumbnail(session, index, max_side, done));
    }

    fn cover(
        &self,
        id: &BookId,
        _policy: ArchivePolicy,
        max_side: u32,
        on_cover: Done<ImageResult>,
        on_count: Option<Done<CountResult>>,
    ) {
        self.dispatch(|client| client.cover(id, max_side, on_cover, on_count));
    }

    fn cancel_covers(&self) {
        self.dispatch(|client| (client.cancel_covers(), Vec::new()));
    }

    fn probe_page_count(&self, id: &BookId, _policy: ArchivePolicy, done: Done<CountResult>) {
        self.dispatch(|client| client.probe_page_count(id, done));
    }
}

impl BookImporter for WorkerBackend {
    fn import(
        &self,
        file: UploadHandle,
        _policy: ArchivePolicy,
        done: Done<Result<ImportedBook, BackendError>>,
    ) {
        let browser_file = take_file(file.key);
        self.dispatch(|client| client.import(&file, browser_file, done));
    }

    fn sweep(&self, keep: Vec<BookId>, explicit_clear: bool, done: Done<super::SweepReport>) {
        self.dispatch(|client| client.sweep(keep, (!explicit_clear).then(js_sys::Date::now), done));
    }

    fn discard(&self, id: &BookId) {
        crate::book_availability::web_inventory().remove(id);
        self.dispatch(|client| (client.discard(id), Vec::new()));
    }

    fn discarder(&self) -> DiscardUpload {
        Arc::new(|id| {
            if let Ok(backend) = shared() {
                crate::book_availability::web_inventory().remove(id);
                backend.dispatch(|client| (client.discard_stale(id), Vec::new()));
            }
        })
    }

    fn pending_canceller(&self) -> CancelPending {
        Rc::new(|| {
            if let Ok(backend) = shared() {
                let cancelled = backend.client.borrow_mut().cancel_queued_imports();
                tracing::debug!(cancelled, "cancelled queued imports");
            }
        })
    }
}
