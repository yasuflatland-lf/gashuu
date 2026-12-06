use crate::stores::PersistenceContext;
use crate::{
    backend, book_availability, i18n,
    platform::web::{storage as web_storage, storage_status},
    refresh_library_carousel, CarouselFocus, CarouselRefresh, ViewerWindow,
};
use slint::ComponentHandle;
use std::{cell::RefCell, rc::Rc};

/// Wires notice dismissal and owns the single `storage_inventory_changed` handler.
/// That handler re-reads `navigator.storage` status, recomputes guidance, and
/// refreshes the carousel. The epoch drops stale async results.
pub(crate) fn wire_storage_status(
    ui: &ViewerWindow,
    carousel: &CarouselRefresh,
    persistence: &PersistenceContext,
) {
    let current_kind = Rc::new(RefCell::new(None::<String>));
    let epochs = crate::ui_marshal::EpochCounter::new();
    ui.on_storage_notice_dismissed({
        let weak = ui.as_weak();
        let current_kind = Rc::clone(&current_kind);
        let persistence = persistence.clone();
        move || {
            if let Some(kind) = current_kind.borrow().as_ref() {
                let mut dismissed = persistence
                    .settings
                    .borrow()
                    .web_guidance_dismissed()
                    .clone();
                dismissed.insert(kind.clone());
                persistence
                    .settings
                    .borrow_mut()
                    .set_web_guidance_dismissed(dismissed);
                if let Err(error) = persistence.save_settings() {
                    tracing::warn!(%error, "failed to save storage notice dismissal");
                }
            }
            if let Some(ui) = weak.upgrade() {
                ui.set_storage_notice_visible(false);
            }
        }
    });
    ui.on_storage_inventory_changed({
        let weak = ui.as_weak();
        let carousel = carousel.clone();
        let persistence = persistence.clone();
        let current_kind = Rc::clone(&current_kind);
        move || {
            let guard = epochs.advance();
            let weak = weak.clone();
            let carousel = carousel.clone();
            let persistence = persistence.clone();
            let current_kind = Rc::clone(&current_kind);
            wasm_bindgen_futures::spawn_local(async move {
                let status = web_storage::read_status().await;
                if !guard.is_current() {
                    return;
                }
                let Some(ui) = weak.upgrade() else {
                    return;
                };
                let inventory = book_availability::web_inventory();
                let missing = carousel
                    .library
                    .borrow()
                    .books()
                    .iter()
                    .filter(|book| !inventory.contains(book.id()))
                    .count();
                let guidance = storage_status::guidance(&status, missing);
                *current_kind.borrow_mut() = guidance.kind().map(str::to_owned);
                let (visible, changed) = {
                    let mut settings = persistence.settings.borrow_mut();
                    let mut dismissed = settings.web_guidance_dismissed().clone();
                    let visible = storage_status::notice_visible(&guidance, &mut dismissed);
                    let changed = &dismissed != settings.web_guidance_dismissed();
                    if changed {
                        settings.set_web_guidance_dismissed(dismissed);
                    }
                    (visible, changed)
                };
                if changed {
                    if let Err(error) = persistence.save_settings() {
                        tracing::warn!(%error, "failed to reset storage notice dismissal");
                    }
                }
                let (title, usage, protection, notice) =
                    i18n::dynamic::storage_text(carousel.localizer.loader(), &status, &guidance);
                ui.set_storage_title(title.into());
                ui.set_storage_usage_text(usage.into());
                ui.set_storage_protected(protection.into());
                ui.set_storage_notice_text(notice.into());
                ui.set_storage_notice_visible(visible);
                refresh_library_carousel(&ui, &carousel, CarouselFocus::Keep);
            });
        }
    });
    ui.invoke_storage_inventory_changed();
}

pub(crate) fn wire_startup_sweep(
    ui: &ViewerWindow,
    carousel: &CarouselRefresh,
    importer: Option<&dyn backend::BookImporter>,
    library_loaded: bool,
) {
    let Some(importer) = importer.filter(|_| library_loaded) else {
        return;
    };
    let weak = ui.as_weak();
    let inventory = book_availability::web_inventory();
    let ids: Vec<_> = carousel
        .library
        .borrow()
        .books()
        .iter()
        .map(|book| book.id().clone())
        .collect();
    importer.sweep(
        ids,
        false,
        Box::new(move |report| {
            inventory.replace(report.present);
            if let Some(ui) = weak.upgrade() {
                ui.invoke_storage_inventory_changed();
            }
        }),
    );
}
