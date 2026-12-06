use crate::{
    add_controller, apply_add_report,
    backend::BookServices,
    picker::{forget_uploads, BookPicker, PickedBook, UploadHandle},
    stores::PersistenceContext,
    ui_marshal::with_ui,
    CarouselRefresh, ViewerWindow,
};
#[cfg(target_arch = "wasm32")]
use crate::{backend::BackendError, i18n, picker::web::PickerNotice};
use slint::ComponentHandle;
use std::{
    cell::Cell,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex},
};

type PickedSlot = Arc<Mutex<Vec<PickedBook>>>;

fn lock_picks(slot: &PickedSlot) -> std::sync::MutexGuard<'_, Vec<PickedBook>> {
    slot.lock().expect("picked slot mutex poisoned")
}

fn deliver_picks(
    weak: &slint::Weak<ViewerWindow>,
    slot: &PickedSlot,
    folder: bool,
    picks: Vec<PickedBook>,
) {
    // A rejected web selection can have a notice even though it has no handles.
    #[cfg(target_arch = "wasm32")]
    let has_notice = !folder && crate::picker::web::has_notice();
    #[cfg(not(target_arch = "wasm32"))]
    let has_notice = false;
    if picks.is_empty() && !has_notice {
        return;
    }
    let ui = weak.upgrade();
    let stale = if ui.is_some() {
        std::mem::replace(&mut *lock_picks(slot), picks)
    } else {
        picks
    };
    forget_uploads(&partition_picks(stale).1);
    if let Some(ui) = ui {
        ui.invoke_add_picked(folder);
    }
}

fn partition_picks(picks: Vec<PickedBook>) -> (Vec<PathBuf>, Vec<UploadHandle>) {
    let mut paths = Vec::new();
    let mut uploads = Vec::new();
    for pick in picks {
        match pick {
            PickedBook::Path(path) => paths.push(path),
            PickedBook::Upload(file) => uploads.push(file),
        }
    }
    debug_assert!(paths.is_empty() || uploads.is_empty());
    (paths, uploads)
}

/// Registers the add-books/add-folder callbacks onto `ui`.
/// Wiring dependencies follow the Wiring contexts section in docs/conventions.md.
pub(crate) fn wire_add_handlers(
    ui: &ViewerWindow,
    picker: &Rc<dyn BookPicker>,
    adder: &Rc<add_controller::AddController>,
    carousel: &CarouselRefresh,
    persistence: &PersistenceContext,
    services: &BookServices,
) {
    let picked_slot = PickedSlot::default();
    let pending_folder = Rc::new(Cell::new(None));
    {
        let picker = Rc::clone(picker);
        let weak = ui.as_weak();
        let slot = picked_slot.clone();
        ui.on_add_books(move || {
            let weak = weak.clone();
            let slot = slot.clone();
            picker.pick_books(Box::new(move |picks| {
                deliver_picks(&weak, &slot, false, picks)
            }));
        });
    }
    {
        let picker = Rc::clone(picker);
        let weak = ui.as_weak();
        let slot = picked_slot.clone();
        ui.on_add_folder(move || {
            let weak = weak.clone();
            let slot = slot.clone();
            picker.pick_folder(Box::new(move |pick| {
                deliver_picks(&weak, &slot, true, pick.into_iter().collect());
            }));
        });
    }
    {
        let weak = ui.as_weak();
        let adder = adder.clone();
        let picked_slot = picked_slot.clone();
        let pending_folder = pending_folder.clone();
        #[cfg(target_arch = "wasm32")]
        let carousel = carousel.clone();
        let persistence = persistence.clone();
        let services = services.clone();
        ui.on_add_picked(move |folder| {
            pending_folder.take();
            let picks = std::mem::take(&mut *lock_picks(&picked_slot));
            let (paths, uploads) = partition_picks(picks);
            let op = if folder { "add-folder" } else { "add-books" };
            let policy = persistence.settings.borrow().archive_policy();
            if !paths.is_empty() {
                if !uploads.is_empty() {
                    // A mixed selection is impossible for platform pickers. In release,
                    // finish the path batch before starting the uploads.
                    *lock_picks(&picked_slot) =
                        uploads.into_iter().map(PickedBook::Upload).collect();
                    pending_folder.set(Some(folder));
                }
                adder.start(weak.clone(), paths, policy, op);
                return;
            }
            #[cfg(target_arch = "wasm32")]
            let notice = crate::picker::web::take_notice()
                .map(|notice| picker_notice_text(carousel.localizer.loader(), notice));
            #[cfg(not(target_arch = "wasm32"))]
            let notice: Option<String> = None;

            if !uploads.is_empty() {
                if let Some(importer) = services.importer.as_deref() {
                    adder.start_import(weak.clone(), uploads, policy, op, notice, importer);
                    return;
                }
                forget_uploads(&uploads);
                if let Some(ui) = weak.upgrade() {
                    #[cfg(target_arch = "wasm32")]
                    if let Err(error) = crate::backend::web::shared() {
                        let message =
                            i18n::dynamic::backend_error_text(carousel.localizer.loader(), &error);
                        ui.set_add_toast_text(append_notice(message, notice).into());
                    }
                    ui.invoke_focus_carousel();
                }
            } else if let (Some(ui), Some(notice)) = (weak.upgrade(), notice) {
                ui.set_status_text("".into());
                ui.set_add_toast_text(notice.into());
                ui.invoke_focus_carousel();
            }
        });
    }

    // Bulk-add progress tick (issue 206): a probe completed; update the status to
    // "Adding… (done/total)". Epoch-guarded, so superseded ticks are already dropped.
    {
        let ui_weak = ui.as_weak();
        let carousel = carousel.clone();
        ui.on_add_progress(move |done, total| {
            with_ui(&ui_weak, |ui| {
                let done = done.max(0) as usize;
                let total = total.max(0) as usize;
                // A new add is underway: clear any lingering error toast from the
                // previous add so it doesn't float over this operation's progress.
                ui.set_add_toast_text("".into());
                ui.set_status_text(
                    crate::i18n::dynamic::adding_progress(carousel.localizer.loader(), done, total)
                        .into(),
                );
                // Show the bottom progress hairline and advance its determinate
                // fill. Epoch-guarded upstream, so only live-generation ticks reach here.
                ui.set_add_active(true);
                ui.set_add_progress_ratio(crate::add_controller::add_progress_ratio(done, total));
            })
        });
    }

    // Bulk-add finalize (issue 206): drain this generation's outcomes (epoch-guarded;
    // `None` = superseded), then mutate + save the library together on the UI thread
    // before running the rest of the add tail.
    {
        let ui_weak = ui.as_weak();
        let adder = Rc::clone(adder);
        let carousel = carousel.clone();
        ui.on_add_finalize(move |epoch| {
            let Some(epoch) = crate::ui_marshal::Epoch::from_slint(epoch) else {
                return;
            };
            with_ui(&ui_weak, |ui| {
                let Some((outcomes, op)) = adder.take_outcomes(epoch) else {
                    return;
                };
                #[cfg(target_arch = "wasm32")]
                let import_notice = import_failure_notice(&outcomes, &carousel.localizer);
                apply_add_report(&ui, &carousel, outcomes, op, carousel.localizer.loader());
                let notice = adder.take_picker_notice();
                #[cfg(target_arch = "wasm32")]
                let notice = [notice, import_notice]
                    .into_iter()
                    .flatten()
                    .reduce(|a, b| format!("{a}\n{b}"));
                if let Some(notice) = notice {
                    ui.set_add_toast_text(
                        append_notice(ui.get_add_toast_text().to_string(), Some(notice)).into(),
                    );
                }
                // This generation's add is complete — hide the progress hairline.
                // (Superseded finalizes returned early above, so a newer in-flight
                // add's bar is left running for its own finalize to retire.)
                ui.set_add_active(false);
                if let Some(folder) = pending_folder.take() {
                    ui.invoke_add_picked(folder);
                }
            })
        });
    }
}

#[cfg(target_arch = "wasm32")]
fn import_failure_notice(
    outcomes: &[add_controller::ProbeOutcome],
    localizer: &i18n::Localizer,
) -> Option<String> {
    use add_controller::{ProbeKind, ProbeSubject};
    use gashuu_worker::import::{STORAGE_FULL, UNREADABLE_UPLOAD};

    let mut notices = Vec::new();
    let loader = localizer.loader();
    let mut unreadable = 0;
    for outcome in outcomes {
        if let (ProbeSubject::Upload(_), ProbeKind::Unreadable { error }) =
            (&outcome.subject, &outcome.kind)
        {
            let notice = match error {
                BackendError::Other { detail } if detail == UNREADABLE_UPLOAD => {
                    unreadable += 1;
                    continue;
                }
                BackendError::Other { detail } if detail == STORAGE_FULL => {
                    i18n::dynamic::web_storage_full(loader)
                }
                BackendError::StorageUnavailable
                | BackendError::WorkerUnavailable
                | BackendError::BookLocked
                | BackendError::Missing { .. } => i18n::dynamic::backend_error_text(loader, error),
                _ => continue,
            };
            if !notices.contains(&notice) {
                notices.push(notice);
            }
        }
    }
    if unreadable > 0 {
        notices.push(i18n::dynamic::web_unreadable_files(loader, unreadable));
    }
    (!notices.is_empty()).then(|| notices.join("\n"))
}

fn append_notice(report: String, notice: Option<String>) -> String {
    match notice {
        Some(notice) if report.is_empty() => notice,
        Some(notice) => format!("{report}\n{notice}"),
        None => report,
    }
}

#[cfg(target_arch = "wasm32")]
fn picker_notice_text(
    loader: &i18n_embed::fluent::FluentLanguageLoader,
    notice: PickerNotice,
) -> String {
    match notice {
        PickerNotice::Unavailable => i18n::dynamic::web_picker_unavailable(loader),
        PickerNotice::Skipped {
            unsupported,
            unreadable,
        } => {
            let mut notices = Vec::new();
            if unsupported > 0 {
                notices.push(i18n::dynamic::web_unsupported_files(loader, unsupported));
            }
            if unreadable > 0 {
                notices.push(i18n::dynamic::web_unreadable_files(loader, unreadable));
            }
            notices.join("\n")
        }
    }
}
