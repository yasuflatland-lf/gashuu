//! Self-update installation: extract the Windows portable `.exe` from a release
//! `.zip`, replace the running binary in place, and relaunch. All side-effecting;
//! the pure "which packaging → which strategy" decision lives in
//! `gashuu_core::update`. Only the AppImage and Windows-portable forms reach
//! here — macOS `.app` (unsigned + quarantine) and deb (package-manager-owned)
//! are deliberately guided-install only.

use crate::update::UpdateError;
use gashuu_core::Packaging;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

/// Extract the Windows portable executable from a release `.zip` into `out_dir`,
/// returning the written path. The Windows release archive contains a single
/// `gashuu.exe`; we take the first entry whose name ends with `.exe`
/// (case-insensitive) and reduce that name to its final path component so a
/// crafted archive can never write outside `out_dir`.
pub(crate) fn extract_exe_from_zip(
    zip_bytes: &[u8],
    out_dir: &Path,
) -> Result<PathBuf, UpdateError> {
    let mut archive = zip::ZipArchive::new(Cursor::new(zip_bytes))
        .map_err(|e| UpdateError::Io(format!("cannot open release zip: {e}")))?;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| UpdateError::Io(format!("cannot read zip entry {i}: {e}")))?;
        let name = String::from_utf8_lossy(entry.name_raw()).into_owned();
        if !name.to_ascii_lowercase().ends_with(".exe") {
            continue;
        }
        let file_name = Path::new(&name)
            .file_name()
            .ok_or_else(|| UpdateError::Io("zip .exe entry has no file name".into()))?;
        let dest = out_dir.join(file_name);
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry
            .read_to_end(&mut bytes)
            .map_err(|e| UpdateError::Io(format!("cannot read zip .exe entry: {e}")))?;
        std::fs::write(&dest, &bytes).map_err(|e| UpdateError::Io(e.to_string()))?;
        return Ok(dest);
    }
    Err(UpdateError::Io("no .exe entry in release zip".into()))
}

/// Replace the running binary in place for a self-replaceable packaging form,
/// returning the executable path to relaunch.
///
/// - **Windows portable**: `verified` is the extracted `.exe`; `self_replace`
///   swaps it over the running `gashuu.exe` (handling the Windows restriction
///   that a running executable cannot be overwritten directly), and the relaunch
///   target is the now-updated `current_exe()`.
/// - **Linux AppImage**: `verified` is the downloaded `.AppImage`. The running
///   executable lives inside a read-only mounted squashfs, so `self_replace`
///   cannot be used. Atomically replace the file at `$APPIMAGE` and relaunch it.
pub(crate) fn apply_self_replace(pkg: Packaging, verified: &Path) -> Result<PathBuf, UpdateError> {
    match pkg {
        Packaging::WindowsPortable => {
            self_replace::self_replace(verified)
                .map_err(|e| UpdateError::Io(format!("self-replace failed: {e}")))?;
            std::env::current_exe().map_err(|e| UpdateError::Io(e.to_string()))
        }
        Packaging::LinuxAppImage => apply_appimage(verified),
        other => Err(UpdateError::Io(format!(
            "self-replace is not supported for {other:?}"
        ))),
    }
}

#[cfg(unix)]
fn apply_appimage(verified: &Path) -> Result<PathBuf, UpdateError> {
    let appimage = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .ok_or_else(|| {
            UpdateError::Io("$APPIMAGE is not set; not running as an AppImage".into())
        })?;
    replace_appimage(verified, &appimage).map_err(|e| UpdateError::Io(e.to_string()))?;
    Ok(appimage)
}

#[cfg(unix)]
fn replace_appimage(verified: &Path, appimage: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    // Stage beside the target so the rename is atomic even across download mounts.
    let parent = appimage.parent().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid AppImage path")
    })?;
    let mut source = std::fs::File::open(verified)?;
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    // Copy only bytes into the private file. Only the owner needs to relaunch it.
    std::io::copy(&mut source, staged.as_file_mut())?;
    staged
        .as_file()
        .set_permissions(std::fs::Permissions::from_mode(0o700))?;
    staged.persist(appimage)?;
    Ok(())
}

/// AppImages only exist on Linux; this stub keeps the crate compiling on
/// non-Unix targets where `PermissionsExt` is unavailable.
#[cfg(not(unix))]
fn apply_appimage(_verified: &Path) -> Result<PathBuf, UpdateError> {
    Err(UpdateError::Io(
        "AppImage self-replace is only supported on Unix".into(),
    ))
}

/// Persist, then spawn — in that order. Split out of `relaunch_and_exit` so the
/// ORDER is unit-testable without exiting the test process. The order is
/// load-bearing: the replacement process reads `settings.json` / `library.json`
/// at startup, so anything written after the spawn can be read stale (and then
/// clobbered) by the new instance.
fn persist_then_spawn(
    persist: impl FnOnce(),
    spawn: impl FnOnce() -> std::io::Result<()>,
) -> std::io::Result<()> {
    persist();
    spawn()
}

/// Run the exit persistence, spawn the freshly replaced executable, and exit this
/// process. Never returns. A spawn failure is logged but still ends in `exit(0)`:
/// the update is already applied on disk, so exiting (and letting the user reopen
/// the app) is better than continuing to run the stale, now-deleted binary.
pub(crate) fn relaunch_and_exit(exe: &Path, persist: impl FnOnce()) -> ! {
    let spawned = persist_then_spawn(persist, || {
        std::process::Command::new(exe).spawn().map(|_| ())
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "failed to relaunch after self-update");
    }
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::CompressionMethod;

    /// Build a tiny in-memory zip from `(name, bytes)` entries. `Stored` avoids
    /// depending on any compression feature for the test itself.
    fn zip_with(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        for (name, bytes) in entries {
            w.start_file(*name, opts).unwrap();
            w.write_all(bytes).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn extracts_single_exe_entry() {
        let zip = zip_with(&[
            ("readme.txt", b"hello"),
            ("gashuu.exe", b"MZ\x90\x00fake-pe"),
        ]);
        let dir = tempfile::tempdir().unwrap();
        let path = extract_exe_from_zip(&zip, dir.path()).unwrap();
        assert_eq!(path.file_name().unwrap(), "gashuu.exe");
        assert_eq!(std::fs::read(&path).unwrap(), b"MZ\x90\x00fake-pe");
    }

    #[test]
    fn picks_exe_case_insensitively() {
        let zip = zip_with(&[("Gashuu.EXE", b"payload")]);
        let dir = tempfile::tempdir().unwrap();
        let path = extract_exe_from_zip(&zip, dir.path()).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"payload");
    }

    #[test]
    fn errors_when_no_exe_entry() {
        let zip = zip_with(&[("readme.txt", b"hello")]);
        let dir = tempfile::tempdir().unwrap();
        assert!(extract_exe_from_zip(&zip, dir.path()).is_err());
    }

    #[test]
    fn strips_directory_components_from_entry_name() {
        // A crafted entry name with path segments must not escape out_dir.
        let zip = zip_with(&[("nested/dir/gashuu.exe", b"payload")]);
        let dir = tempfile::tempdir().unwrap();
        let path = extract_exe_from_zip(&zip, dir.path()).unwrap();
        assert_eq!(path.parent().unwrap(), dir.path());
        assert_eq!(path.file_name().unwrap(), "gashuu.exe");
    }

    #[cfg(unix)]
    #[test]
    fn replaced_appimage_is_executable_only_by_its_owner() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let verified = dir.path().join("download");
        let appimage = dir.path().join("gashuu.AppImage");
        std::fs::write(&verified, b"updated").unwrap();
        std::fs::write(&appimage, b"original").unwrap();

        replace_appimage(&verified, &appimage).unwrap();

        assert_eq!(std::fs::read(&appimage).unwrap(), b"updated");
        let mode = appimage.metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o7777, 0o700);
    }

    #[cfg(unix)]
    #[test]
    fn appimage_update_leaves_existing_staging_symlink_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let verified = dir.path().join("download");
        let appimage = dir.path().join("gashuu.AppImage");
        let unrelated = dir.path().join("unrelated");
        let link = dir.path().join("gashuu.AppImage.new");
        std::fs::write(&verified, b"updated").unwrap();
        std::fs::write(&unrelated, b"untouched").unwrap();
        std::os::unix::fs::symlink(&unrelated, &link).unwrap();

        replace_appimage(&verified, &appimage).unwrap();

        assert_eq!(std::fs::read(unrelated).unwrap(), b"untouched");
        assert!(link.is_symlink());
        assert!(!appimage.is_symlink());
    }

    #[test]
    fn persist_runs_before_spawn() {
        let log = RefCell::new(Vec::new());
        persist_then_spawn(
            || log.borrow_mut().push("persist"),
            || {
                log.borrow_mut().push("spawn");
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(*log.borrow(), ["persist", "spawn"]);
    }

    #[test]
    fn persist_runs_even_when_spawn_fails() {
        let persisted = RefCell::new(false);
        let result = persist_then_spawn(
            || *persisted.borrow_mut() = true,
            || {
                Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "no such exe",
                ))
            },
        );
        assert!(*persisted.borrow());
        assert!(result.is_err());
    }

    #[test]
    fn spawn_result_is_propagated() {
        let result = persist_then_spawn(|| {}, || Ok(()));
        assert!(result.is_ok());
    }
}
