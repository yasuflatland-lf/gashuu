//! Page-membership policy and safety limits for archive/directory entries.
//!
//! Owns the rules that decide whether an entry becomes a page and how it may be
//! read safely: image-extension admission (`IMAGE_EXTS`, `has_image_ext`),
//! entry classification (`EntryClass`, `classify_entry`), zip-slip path
//! containment (`enclosed_name`), and the shared per-entry byte ceiling
//! (`MAX_ENTRY_BYTES`, `cap_or_reject`) that guards streaming reads, plus the
//! post-materialization decision (`reject_over_actual`) required by RAR's
//! non-streaming backend. Used by `FolderSource` (directory walk) and
//! `ZipSource`/`RarSource` (archive entries). Page paths are ordered by
//! `crate::ordering::natural_path_cmp`.

use crate::error::CoreError;
use std::{io::Read, path::Path};

/// Image extensions recognized (case-insensitive).
pub(crate) const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "avif"];

/// Per-file uncompressed ceiling shared by all archive sources. Entries
/// declaring more are skipped at open; reads are also capped to this many bytes
/// to defend against size-spoofing archive bombs (manga pages are images, far
/// under this in practice). Lives here (not in `zip`/`rar`) because the ceiling
/// is a property of the archive-entry domain, not of any one container format.
pub(crate) const MAX_ENTRY_BYTES: u64 = 500 * 1024 * 1024;

/// Upper bound on the buffer capacity a read may pre-allocate. `capacity_hint` is a
/// growth hint, never the size defense, and it must NEVER be taken from an entry's
/// DECLARED size: that value is attacker-controlled and may claim `MAX_ENTRY_BYTES`
/// from a file of a few KB. 1 MiB comfortably exceeds a real manga page (so the
/// common read still allocates once) while keeping the worst case per in-flight read
/// three orders of magnitude below the ceiling.
pub(crate) const INITIAL_READ_CAPACITY: usize = 1024 * 1024;
const _: () = assert!((INITIAL_READ_CAPACITY as u64) < MAX_ENTRY_BYTES);
const _: () = assert!(INITIAL_READ_CAPACITY == 1 << 20);

/// The buffer capacity to pre-allocate for an entry whose DECLARED size is
/// `declared`: the declared size when it is small, otherwise [`INITIAL_READ_CAPACITY`].
/// The result is bounded regardless of what the archive header claims; the `Vec`
/// grows from there with the bytes actually read.
pub(crate) fn initial_capacity(declared: u64) -> usize {
    declared.min(INITIAL_READ_CAPACITY as u64) as usize
}

/// True when `path` has a recognized image extension (ASCII case-insensitive).
pub(crate) fn has_image_ext(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            IMAGE_EXTS
                .iter()
                .any(|known| ext.eq_ignore_ascii_case(known))
        })
}

/// True when `path` is macOS archive/filesystem metadata rather than a real
/// image page. Returns true when EITHER the final file-name component starts
/// with `.` (covers AppleDouble resource forks like `._cover.jpg` and dotfiles
/// like `.DS_Store`), OR any path component equals `__MACOSX`.
///
/// macOS resource forks carry the original file's image extension (`._x.jpg`)
/// and, because `natural_cmp` orders case-insensitively (`'_'` < `'d'`), the
/// `__MACOSX/...` tree sorts AHEAD of the real folder — so without this filter
/// such an entry can be decoded as page 0 (the cover) and fail. A real image
/// name never starts with `.`, so this exclusion is safe.
pub(crate) fn is_macos_metadata(path: &std::path::Path) -> bool {
    use std::path::Component;
    let starts_with_dot = path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| name.starts_with('.'));
    let in_macosx = path
        .components()
        .any(|comp| matches!(comp, Component::Normal(p) if p == std::ffi::OsStr::new("__MACOSX")));
    starts_with_dot || in_macosx
}

/// The listing decision for one entry, shared by all page sources.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EntryClass {
    /// A real image page within the size ceiling: index it.
    Page,
    /// An oversized image entry: drop it and COUNT it as a user-visible skip.
    Skip,
    /// A directory, non-image, or macOS-metadata entry: drop it WITHOUT counting
    /// (expected noise, never a skip).
    Ignore,
}

/// Whether an entry is a page candidate: not a directory, an image
/// extension, and not macOS metadata. Only candidates are size-checked.
pub(crate) fn is_page_candidate(name: &Path, is_dir: bool) -> bool {
    !is_dir && has_image_ext(name) && !is_macos_metadata(name)
}

/// Classify one entry from its validated `name`, whether it `is_dir`, and its
/// `declared_size` against `max`. A non-candidate (see [`is_page_candidate`])
/// is [`EntryClass::Ignore`]d as expected noise; an image whose declared size
/// exceeds `max` is an [`EntryClass::Skip`] (counted); everything else is an
/// [`EntryClass::Page`]. The membership check precedes the size check, so an
/// oversized NON-image is `Ignore`, never a `Skip`. The format-specific
/// zip-slip guard and entry enumeration stay in each source.
pub(crate) fn classify_entry(
    name: &Path,
    is_dir: bool,
    declared_size: u64,
    max: u64,
) -> EntryClass {
    if !is_page_candidate(name, is_dir) {
        return EntryClass::Ignore;
    }
    if declared_size > max {
        return EntryClass::Skip;
    }
    EntryClass::Page
}

/// Resolve a relative, traversal-free path or reject it. Returns `None` when the
/// entry name is absolute, has a root/prefix component, or contains any `..`
/// component (path traversal). Mirrors `zip::read::ZipFile::enclosed_name`
/// semantics so RAR entries get the same zip-slip protection as ZIP entries.
#[cfg(feature = "rar")]
pub(crate) fn enclosed_name(path: &std::path::Path) -> Option<std::path::PathBuf> {
    use std::path::Component;
    if path.is_absolute() {
        return None;
    }
    let mut out = std::path::PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Normal(p) => out.push(p),
            Component::CurDir => {}
            Component::ParentDir => return None,
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(out)
}

/// Read `src` to the end but capped at `max + 1` bytes, rejecting with
/// [`CoreError::EntryTooLarge`] (named `name`) when the result exceeds `max`.
/// Reading one byte past the ceiling makes an over-limit source detectable:
/// landing on exactly `max + 1` bytes means the real size is over the cap. This is
/// the actual streaming size defense (the constant lives here as `MAX_ENTRY_BYTES`
/// because the ceiling is an archive-entry-domain property). `capacity_hint`
/// pre-sizes the buffer purely as a growth hint — NOT the defense. Callers must
/// never derive it directly from a declared, attacker-controlled size; use
/// [`initial_capacity`] as the single home of that rule, or pass `0` for none.
///
/// Shared by the streaming readers: `FolderSource` file reads and `ZipSource`
/// entry reads. `RarSource` cannot stream-cap (`unrar`'s `read()` materializes
/// the whole entry with no `take`), so it re-validates declared
/// `unpacked_size` before reading and calls `reject_over_actual` afterward.
pub(crate) fn cap_or_reject(
    src: impl Read,
    name: &str,
    max: u64,
    capacity_hint: usize,
) -> Result<Vec<u8>, CoreError> {
    let mut buf = Vec::with_capacity(capacity_hint);
    src.take(max.saturating_add(1)).read_to_end(&mut buf)?;
    if buf.len() as u64 > max {
        return Err(CoreError::EntryTooLarge {
            name: name.to_string(),
            max,
        });
    }
    Ok(buf)
}

/// Reject an already-materialized entry buffer whose ACTUAL length exceeds
/// `max`, mirroring [`cap_or_reject`]'s inclusive boundary (`len > max`
/// rejects). Used by `RarSource`, whose backend cannot stream-cap: `unrar`
/// 0.5.8 exposes only `read() -> Vec<u8>` (its chunk accumulator `ReadToVec`
/// sits behind the private `ProcessMode` trait), so the buffer already exists
/// by the time this runs. This BOUNDS the blast radius to one entry-sized
/// allocation; it does not prevent it.
#[cfg(feature = "rar")]
pub(crate) fn reject_over_actual(
    data: Vec<u8>,
    name: &str,
    max: u64,
) -> Result<Vec<u8>, CoreError> {
    if data.len() as u64 > max {
        return Err(CoreError::EntryTooLarge {
            name: name.to_string(),
            max,
        });
    }
    Ok(data)
}

#[cfg(test)]
mod image_ext_tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn has_image_ext_rejects_non_images() {
        assert!(!has_image_ext(Path::new("notes.txt")));
        assert!(!has_image_ext(Path::new("archive.zip")));
        assert!(!has_image_ext(Path::new("noextension")));
        // `.avi` (video) must not prefix-match the `avif` entry.
        assert!(!has_image_ext(Path::new("video.avi")));
    }
}

#[cfg(test)]
mod macos_metadata_tests {
    use super::is_macos_metadata;
    use std::path::Path;

    #[test]
    fn apple_double_resource_fork_is_metadata() {
        assert!(is_macos_metadata(Path::new("._cover.jpg")));
    }

    #[test]
    fn macosx_tree_entry_is_metadata() {
        assert!(is_macos_metadata(Path::new("__MACOSX/foo/._x.jpg")));
    }

    #[test]
    fn ds_store_is_metadata() {
        assert!(is_macos_metadata(Path::new(".DS_Store")));
    }

    #[test]
    fn nested_real_image_is_not_metadata() {
        assert!(!is_macos_metadata(Path::new("sub/page1.jpg")));
    }

    #[test]
    fn plain_image_name_is_not_metadata() {
        assert!(!is_macos_metadata(Path::new("Cover.jpg")));
    }
}

#[cfg(all(test, feature = "rar"))]
mod enclosed_name_tests {
    use super::enclosed_name;
    use std::path::Path;

    #[test]
    fn parent_dir_traversal_is_rejected() {
        assert_eq!(enclosed_name(Path::new("../evil.png")), None);
    }
}

#[cfg(test)]
mod classify_entry_tests {
    use super::{classify_entry, EntryClass, MAX_ENTRY_BYTES};
    use std::path::Path;

    #[test]
    fn oversized_image_is_a_counted_skip() {
        assert_eq!(
            classify_entry(Path::new("page1.png"), false, 11, 10),
            EntryClass::Skip
        );
    }

    #[test]
    fn macos_metadata_is_ignored_even_when_image_named() {
        // AppleDouble forks / `__MACOSX` trees carry image extensions but are metadata,
        // not pages — Ignored (not a counted skip) via this shared classifier.
        assert_eq!(
            classify_entry(
                Path::new("__MACOSX/Manga/._001.jpg"),
                false,
                1,
                MAX_ENTRY_BYTES
            ),
            EntryClass::Ignore
        );
        assert_eq!(
            classify_entry(Path::new("._cover.jpg"), false, 1, MAX_ENTRY_BYTES),
            EntryClass::Ignore
        );
    }
}

#[cfg(test)]
mod cap_or_reject_tests {
    use super::cap_or_reject;
    use crate::error::CoreError;

    #[test]
    fn exactly_at_cap_is_accepted() {
        let data = vec![0u8; 10];
        let out = cap_or_reject(data.as_slice(), "x.png", 10, 0).expect("at cap");
        assert_eq!(out.len(), 10);
    }

    #[test]
    fn over_cap_rejects_with_entry_too_large() {
        let data = vec![0u8; 11];
        let err = cap_or_reject(data.as_slice(), "big.png", 10, 0).unwrap_err();
        match err {
            CoreError::EntryTooLarge { name, max } => {
                assert_eq!(name, "big.png");
                assert_eq!(max, 10);
            }
            other => panic!("expected EntryTooLarge, got {other:?}"),
        }
    }
}

#[cfg(all(test, feature = "rar"))]
mod reject_over_actual_tests {
    use super::reject_over_actual;
    use crate::error::CoreError;

    #[test]
    fn exactly_at_cap_is_accepted() {
        let out = reject_over_actual(vec![0u8; 10], "x.png", 10).expect("at cap");
        assert_eq!(out.len(), 10);
    }

    #[test]
    fn one_over_cap_rejects_with_entry_too_large() {
        let err = reject_over_actual(vec![0u8; 11], "big.png", 10).unwrap_err();
        match err {
            CoreError::EntryTooLarge { name, max } => {
                assert_eq!(name, "big.png");
                assert_eq!(max, 10);
            }
            other => panic!("expected EntryTooLarge, got {other:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    mod props {
        use super::super::*;
        use proptest::prelude::*;
        use proptest::test_runner::TestCaseResult;

        fn ext() -> impl Strategy<Value = String> {
            prop_oneof![
                "[pP][nN][gG]",
                "[jJ][pP][eE]?[gG]",
                "[aA][vV][iI][fF]",
                "[jJ][pP]([gG][xX])?",
                Just(String::new()),
                "[a-zA-Z]{1,8}",
            ]
        }

        fn rel_path() -> impl Strategy<Value = String> {
            (
                prop::collection::vec(
                    prop_oneof![Just("__MACOSX".to_owned()), "[a-z]{1,6}"],
                    0..=3,
                ),
                prop_oneof![Just("._cover".to_owned()), "[a-z]{1,8}"],
                ext(),
            )
                .prop_map(|(mut dirs, stem, suffix)| {
                    dirs.push(if suffix.is_empty() {
                        stem
                    } else {
                        format!("{stem}.{suffix}")
                    });
                    dirs.join("/")
                })
        }

        fn image_extension(suffix: &str) -> bool {
            matches!(
                suffix.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "avif"
            )
        }

        fn buffer_and_cap() -> impl Strategy<Value = (Vec<u8>, u64)> {
            prop::collection::vec(any::<u8>(), 0..=64).prop_flat_map(|data| {
                let len = data.len() as u64;
                (Just(data), prop_oneof![0u64..80, Just(len), Just(u64::MAX)])
            })
        }

        fn check_read(
            result: Result<Vec<u8>, CoreError>,
            data: Vec<u8>,
            max: u64,
        ) -> TestCaseResult {
            if data.len() as u64 <= max {
                prop_assert_eq!(result.as_ref().ok(), Some(&data));
            } else {
                prop_assert!(
                    matches!(&result, Err(CoreError::EntryTooLarge { name, max: cap }) if name == "page" && *cap == max),
                    "{result:?}"
                );
            }
            Ok(())
        }

        #[test]
        fn ordinary_image_at_production_cap() {
            let page = Path::new("page.png");
            for (size, expected) in [
                (MAX_ENTRY_BYTES - 1, EntryClass::Page),
                (MAX_ENTRY_BYTES, EntryClass::Page),
                (MAX_ENTRY_BYTES + 1, EntryClass::Skip),
            ] {
                assert_eq!(classify_entry(page, false, size, MAX_ENTRY_BYTES), expected);
            }
        }

        proptest! {
            /// Only ordinary image files count, and oversized images count as skips.
            #[test]
            fn prop_classify_is_a_page_iff_image_within_cap(
                name in rel_path(), is_dir in any::<bool>(),
                (max, size) in prop_oneof![0u64..80, Just(MAX_ENTRY_BYTES)].prop_flat_map(|max| (
                    Just(max), prop_oneof![0u64..80, any::<u64>(), Just(max.saturating_sub(1)),
                        Just(max), Just(max + 1)],
                )),
            ) {
                let file = name.rsplit('/').next().unwrap();
                let image = file.rsplit_once('.').is_some_and(|(_, suffix)| image_extension(suffix));
                let metadata = file.starts_with('.') || name.split('/').any(|p| p == "__MACOSX");
                let expected = if is_dir || !image || metadata {
                    EntryClass::Ignore
                } else if size > max {
                    EntryClass::Skip
                } else {
                    EntryClass::Page
                };
                prop_assert_eq!(classify_entry(Path::new(&name), is_dir, size, max), expected);
            }

            /// An image suffix must match a supported extension exactly, in any case.
            #[test]
            fn prop_image_extension_is_case_insensitive_and_exact(suffix in ext()) {
                let name = if suffix.is_empty() { "x".to_owned() } else { format!("x.{suffix}") };
                prop_assert_eq!(has_image_ext(Path::new(&name)), image_extension(&suffix));
            }

            /// Streaming reads return the original bytes through the inclusive cap.
            #[test]
            fn prop_cap_or_reject_accepts_exactly_up_to_max((data, max) in buffer_and_cap()) {
                check_read(cap_or_reject(data.as_slice(), "page", max, 0), data, max)?;
            }

            /// Preallocation follows the declared size up to one MiB.
            #[test]
            fn prop_initial_capacity_is_the_declared_size_up_to_one_mib(declared in prop_oneof![
                any::<u64>(), 0..=INITIAL_READ_CAPACITY as u64, Just(INITIAL_READ_CAPACITY as u64),
                Just(INITIAL_READ_CAPACITY as u64 + 1), Just(u64::MAX), Just(0), Just(MAX_ENTRY_BYTES)]) {
                prop_assert_eq!(initial_capacity(declared) as u64, declared.min(INITIAL_READ_CAPACITY as u64));
            }

            /// Safe names retain ordinary components and discard dots. Roots and parent steps are rejected.
            #[cfg(feature = "rar")]
            #[test]
            fn prop_enclosed_name_never_escapes(root in any::<bool>(), parts in prop::collection::vec(
                prop_oneof![Just(".".to_owned()), Just("..".to_owned()), "[a-z]{1,8}",
                    "[a-z]{1,8}\\.png"], 0..=6)) {
                let name = format!("{}{}", if root { "/" } else { "" }, parts.join("/"));
                let expected = (!root && !parts.iter().any(|p| p == "..")).then(||
                    parts.iter().filter(|p| *p != ".").collect::<std::path::PathBuf>());
                let actual = enclosed_name(Path::new(&name));
                prop_assert_eq!(actual.as_deref().map(Path::as_os_str),
                    expected.as_deref().map(Path::as_os_str));
            }

            /// Materialized RAR entries retain their bytes through the inclusive cap.
            #[cfg(feature = "rar")]
            #[test]
            fn prop_reject_over_actual_accepts_exactly_up_to_max((data, max) in buffer_and_cap()) {
                check_read(reject_over_actual(data.clone(), "page", max), data, max)?;
            }
        }
    }
}
