//! Update-checker Rust glue: the startup/manual GitHub Releases check, the
//! update-available dialog's action callbacks, and the settings About-section
//! callbacks. Decision logic lives in `gashuu_core::update`; this module owns
//! the side-effecting glue (HTTP, download, verify, open/reveal).
//!
//! `!Send` constraint: `Rc<RefCell<Settings>>` is `!Send`, so it can never be
//! captured by a `rayon::spawn` closure nor a `slint::invoke_from_event_loop`
//! closure — both require `Send`. Only `slint::Weak<ViewerWindow>` and owned
//! data (`String`, `ReleaseInfo`, `Option<..>`, `bool`) may cross into those
//! closures. The fetched `ReleaseInfo` is stashed in a UI-thread `thread_local!`
//! so the dialog's action handlers (which run on the UI thread) can read it
//! without threading the settings cell through a background closure. The check
//! timestamp is recorded on the UI thread BEFORE spawning, so the background
//! path never needs the settings cell either. `reveal_download` /
//! `download_and_verify`'s rayon closures follow the same rule: they capture
//! only `weak` and the owned `Packaging`/`ReleaseInfo`, never `settings`.

use crate::stores::{save_settings, SettingsStoreHandle};
use crate::update::install::{apply_self_replace, extract_exe_from_zip, relaunch_and_exit};
use crate::update::net::{download_bytes, fetch_latest_release_json};
use crate::update::{UpdateError, CURRENT_VERSION, RELEASES_PAGE_URL};
use crate::{Strings, ViewerWindow};
use gashuu_core::{
    detect_packaging, focus_target_after_dialog, is_action_allowed, is_verified,
    parse_latest_release, parse_sha256sums, select_asset, should_check, should_notify, FocusTarget,
    ModalStack, Packaging, ReleaseInfo, Settings, UpdateDialogAction, UpdateStrategy,
    CHECK_INTERVAL_SECS,
};
use slint::ComponentHandle;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

/// A manual check takes precedence when requests share a fetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckRequest {
    Automatic,
    Manual,
}

#[derive(Debug, Default)]
struct CheckFlight {
    in_flight: Cell<Option<CheckRequest>>,
}

impl CheckFlight {
    /// Return true only for the request that starts the fetch.
    fn begin(&self, request: CheckRequest) -> bool {
        let idle = self.in_flight.get().is_none();
        if idle || request == CheckRequest::Manual {
            self.in_flight.set(Some(request));
        }
        idle
    }

    fn finish(&self) -> CheckRequest {
        self.in_flight.take().unwrap_or(CheckRequest::Automatic)
    }
}

thread_local! {
    /// UI-thread-only stash for the most recently fetched release, so the
    /// dialog's action handlers can read the download URLs / version without
    /// re-fetching or threading the (`!Send`) settings cell through a
    /// background closure. Only ever read/written from the UI thread.
    static LATEST: RefCell<Option<ReleaseInfo>> = const { RefCell::new(None) };
    static CHECK_FLIGHT: CheckFlight = CheckFlight::default();
}

/// Stash the most recently fetched release for the dialog action handlers.
/// UI-thread only.
fn stash_release(info: ReleaseInfo) {
    LATEST.with(|c| *c.borrow_mut() = Some(info));
}

/// Read back the most recently fetched release (a clone) for the dialog's
/// action handlers. UI-thread only.
fn latest_release() -> Option<ReleaseInfo> {
    LATEST.with(|c| c.borrow().clone())
}

fn now_unix() -> i64 {
    crate::clock::unix_now_secs() as i64
}

/// Restore keyboard focus after the update dialog is dismissed.
///
/// The update dialog is the TOPMOST modal (ViewerWindow.slint's modal-stack
/// order), so it can be dismissed while OTHER modals are still open: Settings
/// (About -> "Check for updates now"), Settings+Shortcuts, or the delete
/// ConfirmDialog when a background check fires mid-confirmation. Focus must land
/// on the topmost SURVIVING surface, never on the screen behind it — the screen
/// FocusScopes reject every key while `any-modal-open`
/// (ViewerWindow.slint:458), so a screen restore under an open modal leaves the
/// keyboard completely dead (issue #359's failure mode, one layer up).
///
/// Precedence lives in `gashuu_core::focus_target_after_dialog` so it is
/// unit-testable; each if-gated modal is refocused by bumping its focus epoch
/// (the shortcuts-close precedent in `handlers/settings.rs:211-221`).
/// UI-thread only.
fn restore_focus_after_dialog(ui: &ViewerWindow) {
    let stack = ModalStack {
        settings: ui.get_show_settings(),
        shortcuts: ui.get_show_shortcuts(),
        confirm_delete: ui.get_show_confirm_delete(),
    };
    match focus_target_after_dialog(stack, ui.get_screen()) {
        FocusTarget::ConfirmDialog => ui.invoke_focus_confirm(),
        FocusTarget::ShortcutsOverlay => ui.invoke_focus_shortcuts(),
        FocusTarget::SettingsDialog => ui.invoke_focus_settings(),
        FocusTarget::Carousel => ui.invoke_focus_carousel(),
        FocusTarget::Pages => ui.invoke_focus_pages(),
    }
}

/// Start or join a release check. Only automatic requests consult the toggle and throttle.
pub(crate) fn start_update_check(
    ui: &ViewerWindow,
    settings: &RefCell<Settings>,
    settings_store: &SettingsStoreHandle,
    request: CheckRequest,
) {
    let now = now_unix();
    let (enabled, last, skipped) = {
        let s = settings.borrow();
        (
            s.auto_update_check(),
            s.last_update_check(),
            s.skipped_version().map(str::to_owned),
        )
    };
    if request == CheckRequest::Automatic
        && (!enabled || !should_check(last, now, CHECK_INTERVAL_SECS))
    {
        return;
    }
    if request == CheckRequest::Manual {
        ui.set_settings_update_status(ui.global::<Strings>().get_update_status_checking());
    }
    if !CHECK_FLIGHT.with(|flight| flight.begin(request)) {
        return;
    }
    // Record the attempt up-front on the UI thread so the background closures
    // never capture the !Send Rc<RefCell<Settings>>.
    {
        let mut s = settings.borrow_mut();
        s.record_update_check(now);
        if let Err(e) = save_settings(settings_store, &s) {
            tracing::warn!(error = %e, "failed to persist last update check timestamp");
        }
    }
    let weak = ui.as_weak();
    rayon::spawn(move || {
        let result = fetch_latest_release_json()
            .ok()
            .and_then(|j| parse_latest_release(&j).ok());
        let _ = slint::invoke_from_event_loop(move || {
            let request = CHECK_FLIGHT.with(CheckFlight::finish);
            if let Some(ui) = weak.upgrade() {
                apply_check_result(&ui, request, result, skipped.as_deref());
            }
        });
    });
}

/// Apply the result on the UI thread. The download pipeline owns the busy dialog.
fn apply_check_result(
    ui: &ViewerWindow,
    request: CheckRequest,
    result: Option<ReleaseInfo>,
    skipped: Option<&str>,
) {
    let manual = request == CheckRequest::Manual;
    if ui.get_update_in_progress() {
        if manual {
            ui.set_settings_update_status(Default::default());
        }
        return;
    }

    let skipped = if manual { None } else { skipped };
    match result {
        Some(info) if should_notify(CURRENT_VERSION, &info.version, skipped) => {
            ui.set_update_current_version(CURRENT_VERSION.into());
            ui.set_update_latest_version(info.version.clone().into());
            ui.set_update_notes_available(!info.release_page_url.is_empty());
            ui.set_update_status_text(Default::default());
            if manual {
                ui.set_settings_update_status(Default::default());
            }
            stash_release(info);
            ui.set_show_update_available(true);
        }
        Some(_) if manual => {
            ui.set_settings_update_status(ui.global::<Strings>().get_update_status_latest());
        }
        None if manual => {
            ui.set_settings_update_status(ui.global::<Strings>().get_update_status_failed());
        }
        _ => {}
    }
}

/// Wire the update-related callbacks. Called once at startup. Seeds the
/// About section's version + toggle from the current settings, then
/// registers the update-available dialog's action callbacks and the
/// settings check-now / auto-update-toggle callbacks.
pub(crate) fn wire_update_handlers(
    ui: &ViewerWindow,
    settings: &Rc<RefCell<Settings>>,
    settings_store: &SettingsStoreHandle,
) {
    ui.set_settings_app_version(CURRENT_VERSION.into());
    ui.set_settings_auto_update_check(settings.borrow().auto_update_check());

    // Release notes → open the release page in the browser. No settings
    // capture needed; runs entirely on the UI thread.
    ui.on_update_notes(|| {
        if let Err(e) = opener::open(RELEASES_PAGE_URL) {
            tracing::warn!(error = %e, "failed to open release notes page");
        }
    });

    // Later → the .slint already flipped show-update-available=false; nothing to persist.
    // Restore keyboard focus to the screen underneath or key input is dead (issue #359).
    {
        let weak = ui.as_weak();
        ui.on_update_later(move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if !is_action_allowed(UpdateDialogAction::Later, ui.get_update_in_progress()) {
                return;
            }
            restore_focus_after_dialog(&ui);
        });
    }

    // Skip this version → persist skipped_version so it is never re-notified. Restore
    // keyboard focus to the screen underneath the dismissed dialog (issue #359).
    {
        let weak = ui.as_weak();
        let settings = Rc::clone(settings);
        let settings_store = Rc::clone(settings_store);
        ui.on_update_skip(move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if !is_action_allowed(UpdateDialogAction::Skip, ui.get_update_in_progress()) {
                return;
            }
            if let Some(info) = latest_release() {
                let mut s = settings.borrow_mut();
                s.skip_version(info.version);
                if let Err(e) = save_settings(&settings_store, &s) {
                    tracing::warn!(error = %e, "failed to persist skipped update version");
                }
            }
            restore_focus_after_dialog(&ui);
        });
    }

    // Update now → dispatch by packaging strategy. Only `weak` and the
    // stashed, owned `ReleaseInfo` cross into this closure — never `settings`.
    {
        let weak = ui.as_weak();
        ui.on_update_accept(move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if !is_action_allowed(UpdateDialogAction::Accept, ui.get_update_in_progress()) {
                return;
            }
            let Some(info) = latest_release() else {
                return;
            };
            let exe = std::env::current_exe().unwrap_or_default();
            let appimage = std::env::var_os("APPIMAGE");
            let pkg = detect_packaging(&exe, appimage.as_deref());
            match pkg.strategy() {
                UpdateStrategy::ExternalInstall => {
                    if let Err(e) = opener::open(RELEASES_PAGE_URL) {
                        tracing::warn!(error = %e, "failed to open release page");
                    }
                    // This branch dismisses the dialog (ManualInstall/SelfReplace keep it
                    // open), so restore focus to the screen underneath (issue #359).
                    ui.set_show_update_available(false);
                    restore_focus_after_dialog(&ui);
                }
                UpdateStrategy::ManualInstall => {
                    reveal_download(&ui, pkg, info);
                }
                UpdateStrategy::SelfReplace => {
                    self_replace_update(&ui, pkg, info);
                }
            }
        });
    }

    // Auto-update toggle persists immediately (unlike other settings, which batch-save
    // on dialog close) so the preference survives an abnormal exit.
    {
        let settings = Rc::clone(settings);
        let settings_store = Rc::clone(settings_store);
        ui.on_settings_set_auto_update_check(move |v| {
            let mut s = settings.borrow_mut();
            s.set_auto_update_check(v);
            if let Err(e) = save_settings(&settings_store, &s) {
                tracing::warn!(error = %e, "failed to persist auto-update toggle");
            }
        });
    }
    // A Settings request also upgrades an in-flight startup check.
    {
        let weak = ui.as_weak();
        let settings = Rc::clone(settings);
        let settings_store = Rc::clone(settings_store);
        ui.on_settings_check_for_updates(move || {
            if let Some(ui) = weak.upgrade() {
                start_update_check(&ui, &settings, &settings_store, CheckRequest::Manual);
            }
        });
    }
}

/// Shared setup for a download-driven update action (macOS reveal, self-replace):
/// mark the dialog busy with a localized "downloading" status and hand back a
/// weak handle for the background closure to marshal UI updates through. This does
/// NOT start the download — the caller spawns that; here it only flips the UI into
/// the in-progress state.
fn mark_download_in_progress(ui: &ViewerWindow) -> slint::Weak<ViewerWindow> {
    ui.set_update_in_progress(true);
    ui.set_update_status_text(ui.global::<Strings>().get_update_status_downloading());
    ui.as_weak()
}

/// Shared failure handling for a download-driven update action: clear the busy
/// flag, log `context`, surface the localized "download failed" status, and fall
/// back to opening the release page so the user is never stranded on a broken
/// update. Runs on the UI thread.
fn report_failure_and_open_release(ui: &ViewerWindow, context: &str, error: &UpdateError) {
    ui.set_update_in_progress(false);
    tracing::warn!(error = %error, "{context}");
    ui.set_update_status_text(ui.global::<Strings>().get_update_status_download_failed());
    if let Err(e) = opener::open(RELEASES_PAGE_URL) {
        tracing::warn!(error = %e, "failed to open release page");
    }
}

/// macOS: download the .zip, verify against SHA256SUMS, save to the Downloads
/// dir, and reveal it in Finder for a manual drag-install. Runs the download on
/// a rayon thread; marshals UI updates back. Only `weak` and owned data
/// (`Packaging`, `ReleaseInfo`) cross the thread boundary — the settings cell
/// is never captured here.
fn reveal_download(ui: &ViewerWindow, pkg: Packaging, info: ReleaseInfo) {
    let weak = mark_download_in_progress(ui);
    rayon::spawn(move || {
        let outcome = download_and_verify(pkg, &info);
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            match outcome {
                Ok(path) => {
                    ui.set_update_in_progress(false);
                    if let Err(e) = opener::reveal(&path) {
                        tracing::warn!(error = %e, "failed to reveal downloaded update in file manager");
                    }
                    ui.set_show_update_available(false);
                    // This arm dismisses the dialog, so it owes the same focus
                    // restore as later/skip/ExternalInstall (issue #359).
                    restore_focus_after_dialog(&ui);
                }
                Err(e) => report_failure_and_open_release(&ui, "update download failed", &e),
            }
        });
    });
}

/// Linux AppImage / Windows portable: download + verify the new artifact,
/// replace the running binary in place, and relaunch. Runs the download and
/// replace on a rayon thread; marshals UI updates back. Only `weak` and owned
/// data (`Packaging`, `ReleaseInfo`) cross the thread boundary — the settings
/// cell is never captured here. On any failure the dialog surfaces the error
/// and falls back to opening the release page for a manual download.
fn self_replace_update(ui: &ViewerWindow, pkg: Packaging, info: ReleaseInfo) {
    let weak = mark_download_in_progress(ui);
    rayon::spawn(move || {
        let outcome = prepare_self_replace(pkg, &info);
        let _ = slint::invoke_from_event_loop(move || match outcome {
            Ok(exe) => {
                if let Some(ui) = weak.upgrade() {
                    ui.set_update_status_text(
                        ui.global::<Strings>().get_update_status_restarting(),
                    );
                }
                // Let the "restarting" note paint, then persist the session
                // (position, per-book override, geometry, settings) exactly as a
                // normal quit would, and only THEN relaunch + exit.
                slint::Timer::single_shot(std::time::Duration::from_millis(900), move || {
                    let ui = weak.upgrade();
                    relaunch_and_exit(&exe, move || {
                        if let Some(ui) = ui {
                            ui.invoke_persist_before_relaunch();
                        }
                    });
                });
            }
            Err(e) => {
                if let Some(ui) = weak.upgrade() {
                    report_failure_and_open_release(&ui, "self-update failed", &e);
                }
            }
        });
    });
}

/// Download + verify the platform artifact, then replace the running binary in
/// place, returning the executable path to relaunch. For Windows the verified
/// download is the release `.zip` (SHA256SUMS covers the zip, so it is already
/// verified by `download_and_verify`); the `.exe` is extracted from that
/// verified archive before the swap. For AppImage the verified download is the
/// `.AppImage` itself. Runs entirely on a background thread.
fn prepare_self_replace(pkg: Packaging, info: &ReleaseInfo) -> Result<PathBuf, UpdateError> {
    let verified = download_and_verify(pkg, info)?;
    let to_apply = match pkg {
        Packaging::WindowsPortable => {
            let zip_bytes = std::fs::read(&verified).map_err(|e| UpdateError::Io(e.to_string()))?;
            extract_exe_from_zip(&zip_bytes, &std::env::temp_dir())?
        }
        _ => verified,
    };
    apply_self_replace(pkg, &to_apply)
}

/// Download the platform asset + SHA256SUMS, verify, and write the asset into
/// the user's Downloads directory (falling back to the temp dir). Returns the
/// saved path. Shared by the macOS reveal path and the AppImage/Windows
/// self-replace path.
fn download_and_verify(pkg: Packaging, info: &ReleaseInfo) -> Result<PathBuf, UpdateError> {
    let asset = select_asset(pkg, &info.assets)
        .ok_or_else(|| UpdateError::Io("no matching release asset".into()))?;
    let sums_asset = info
        .assets
        .iter()
        .find(|a| a.name == "SHA256SUMS")
        .ok_or_else(|| UpdateError::Io("no SHA256SUMS in release".into()))?;

    let bytes = download_bytes(&asset.download_url)?;
    let sums = download_bytes(&sums_asset.download_url)?;
    let sums = String::from_utf8_lossy(&sums);
    let map = parse_sha256sums(&sums);
    let expected = map
        .get(&asset.name)
        .ok_or_else(|| UpdateError::Verify(format!("{} missing from SHA256SUMS", asset.name)))?;
    if !is_verified(&bytes, expected) {
        return Err(UpdateError::Verify(format!(
            "checksum mismatch for {}",
            asset.name
        )));
    }

    // Defense-in-depth: the asset name is release-supplied. Strip path components before
    // joining onto the Downloads dir so a crafted name (e.g. `../`) can't escape it.
    let file_name = std::path::Path::new(&asset.name)
        .file_name()
        .unwrap_or_else(|| std::ffi::OsStr::new(&asset.name));
    let dir = downloads_dir();
    let dest = dir.join(file_name);
    std::fs::write(&dest, &bytes).map_err(|e| UpdateError::Io(e.to_string()))?;
    Ok(dest)
}

/// The platform Downloads directory, falling back to the temp dir when it
/// cannot be resolved (e.g. a headless/minimal environment).
fn downloads_dir() -> PathBuf {
    directories::UserDirs::new()
        .and_then(|d| d.download_dir().map(|p| p.to_path_buf()))
        .unwrap_or_else(std::env::temp_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::headless_window;
    use CheckRequest::{Automatic, Manual};

    const NEWER: &str = "9999.0.0";

    fn release(version: &str) -> ReleaseInfo {
        ReleaseInfo {
            tag: format!("v{version}"),
            version: version.into(),
            release_page_url: RELEASES_PAGE_URL.into(),
            notes: String::new(),
            assets: Vec::new(),
        }
    }

    fn start_download(ui: &ViewerWindow) {
        apply_check_result(ui, Automatic, Some(release(NEWER)), None);
        assert!(ui.get_show_update_available());
        assert!(!ui.get_update_in_progress());
        mark_download_in_progress(ui);
    }

    #[test]
    fn fd03_second_check_result_during_download_keeps_the_dialog_committed() {
        let ui = headless_window();
        start_download(&ui);
        apply_check_result(&ui, Manual, Some(release(NEWER)), None);
        assert!(ui.get_update_in_progress());
        assert!(ui.get_show_update_available());
        assert_eq!(
            ui.get_update_status_text(),
            ui.global::<Strings>().get_update_status_downloading()
        );
        assert!(!is_action_allowed(
            UpdateDialogAction::Accept,
            ui.get_update_in_progress()
        ));
    }

    #[test]
    fn fd04_later_stays_blocked_after_a_late_check_result() {
        let ui = headless_window();
        start_download(&ui);
        apply_check_result(&ui, Manual, Some(release(NEWER)), None);
        for action in [UpdateDialogAction::Later, UpdateDialogAction::Skip] {
            assert!(!is_action_allowed(action, ui.get_update_in_progress()));
        }
    }

    #[test]
    fn late_check_result_does_not_replace_the_stashed_release() {
        let ui = headless_window();
        start_download(&ui);
        apply_check_result(&ui, Automatic, Some(release("9999.1.0")), None);
        assert_eq!(latest_release().unwrap().version, NEWER);
    }

    #[test]
    fn check_flight_admits_one_check_at_a_time() {
        let flight = CheckFlight::default();
        assert!(flight.begin(Automatic));
        assert!(!flight.begin(Automatic));
        assert!(!flight.begin(Manual));
        assert!(!flight.begin(Automatic));
        assert_eq!(flight.finish(), Manual);
        assert!(flight.begin(Automatic));
    }

    #[test]
    fn check_flight_without_a_manual_join_finishes_automatic() {
        let flight = CheckFlight::default();
        assert!(flight.begin(Automatic));
        assert_eq!(flight.finish(), Automatic);
        assert_eq!(flight.finish(), Automatic);
    }

    #[test]
    fn manual_result_ignores_the_skipped_version() {
        let ui = headless_window();
        apply_check_result(&ui, Automatic, Some(release(NEWER)), Some(NEWER));
        assert!(!ui.get_show_update_available());
        apply_check_result(&ui, Manual, Some(release(NEWER)), Some(NEWER));
        assert!(ui.get_show_update_available());
    }

    #[test]
    fn manual_result_on_the_latest_version_reports_into_settings() {
        let ui = headless_window();
        apply_check_result(&ui, Manual, Some(release(CURRENT_VERSION)), None);
        assert_eq!(
            ui.get_settings_update_status(),
            ui.global::<Strings>().get_update_status_latest()
        );
        assert!(!ui.get_show_update_available());
    }

    #[test]
    fn manual_result_during_download_only_clears_the_checking_status() {
        let ui = headless_window();
        start_download(&ui);
        ui.set_settings_update_status(ui.global::<Strings>().get_update_status_checking());
        apply_check_result(&ui, Manual, None, None);
        assert!(ui.get_settings_update_status().is_empty());
        assert!(ui.get_update_in_progress());
        assert!(ui.get_show_update_available());
        assert_eq!(latest_release().unwrap().version, NEWER);
        assert_eq!(
            ui.get_update_status_text(),
            ui.global::<Strings>().get_update_status_downloading()
        );
    }
}
