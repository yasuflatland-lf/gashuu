use crate::CoreError;
use serde::{Deserialize, Serialize};
use std::{cmp::Ordering, fmt, path::Path};

/// Opaque, UTF-8 identity of a book.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BookId(String);

/// A browser-stored book relative to the OPFS root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoredBook<'a> {
    uuid: &'a str,
    name: &'a str,
}

impl<'a> StoredBook<'a> {
    fn new(uuid: &'a str, name: &'a str) -> Option<Self> {
        fn valid(segment: &str) -> bool {
            !segment.is_empty() && !matches!(segment, "." | "..") && !segment.contains(['/', '\\'])
        }
        (valid(uuid) && valid(name) && !name.starts_with('.')).then_some(Self { uuid, name })
    }

    pub fn uuid(self) -> &'a str {
        self.uuid
    }

    pub fn name(self) -> &'a str {
        self.name
    }
}

impl BookId {
    /// Format a validated browser storage location.
    pub fn for_stored_book(uuid: &str, name: &str) -> Option<Self> {
        StoredBook::new(uuid, name)?;
        Some(Self(format!("books/{uuid}/{name}")))
    }

    /// Parse the validated directory and file name relative to the OPFS root.
    pub fn stored_book(&self) -> Option<StoredBook<'_>> {
        let (uuid, name) = self.0.strip_prefix("books/")?.split_once('/')?;
        StoredBook::new(uuid, name)
    }

    /// Desktop filesystem path or OPFS-relative location.
    pub fn location(&self) -> &Path {
        Path::new(&self.0)
    }

    /// Whether this ID names a legacy session-only demo entry.
    pub fn is_session_only(&self) -> bool {
        self.0.starts_with("gashuu-web:")
    }

    /// Derive a folder name or file stem from the location.
    pub fn derived_title(&self, is_dir: bool) -> String {
        crate::display_title(self.location(), is_dir)
    }

    /// Wrap a raw, unvalidated identity. Prefer a path or stored-book constructor.
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }

    pub fn from_canonical_path(path: &Path) -> Result<Self, CoreError> {
        path.to_str()
            .map(Self::new)
            .ok_or_else(|| CoreError::NonUtf8Path {
                path: path.to_string_lossy().into_owned(),
            })
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Path-component order used by the `BTreeSet` in `Library::remove_many`.
impl Ord for BookId {
    fn cmp(&self, other: &Self) -> Ordering {
        // Preserve desktop path order, breaking component ties to agree with string equality.
        self.location()
            .cmp(other.location())
            .then_with(|| self.0.cmp(&other.0))
    }
}

impl PartialOrd for BookId {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for BookId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serde_is_a_bare_string() {
        let json = r#""/m/a.cbz""#;
        let id: BookId = serde_json::from_str(json).unwrap();
        assert_eq!(id, BookId::new("/m/a.cbz"));
        assert_eq!(serde_json::to_string(&id).unwrap(), json);
    }

    #[test]
    fn from_canonical_path_accepts_utf8() {
        assert_eq!(
            BookId::from_canonical_path(Path::new("/m/本.cbz")).unwrap(),
            BookId::new("/m/本.cbz")
        );
    }

    #[test]
    #[cfg(unix)]
    fn from_canonical_path_rejects_non_utf8() {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

        let path = Path::new(OsStr::from_bytes(b"/m/\xff.cbz"));
        assert!(matches!(
            BookId::from_canonical_path(path),
            Err(CoreError::NonUtf8Path { path: lossy }) if lossy == path.to_string_lossy()
        ));
    }

    #[test]
    fn stored_book_round_trips() {
        for name in ["a b.cbz", "漫画.cbz"] {
            let id = BookId::for_stored_book("uuid", name).unwrap();
            assert_eq!(id.as_str(), format!("books/uuid/{name}"));
            let stored = id.stored_book().unwrap();
            assert_eq!(stored.uuid(), "uuid");
            assert_eq!(stored.name(), name);
        }
    }

    #[test]
    fn stored_book_rejects_invalid_ids() {
        for raw in [
            "books/../x",
            "books/a",
            "other/a/b.cbz",
            r"books/a/b\c.cbz",
            "books/a/.content-key",
            "books//b.cbz",
            "books/./b.cbz",
            "books/a/b.cbz/extra",
            "books/a/",
            "/manga/books/a/b.cbz",
        ] {
            assert!(BookId::new(raw).stored_book().is_none(), "{raw}");
        }
    }

    #[test]
    fn for_stored_book_rejects_invalid_segments() {
        for (uuid, name) in [
            ("", "a.cbz"),
            ("..", "a.cbz"),
            ("u", ".content-key"),
            ("u", "a/b.cbz"),
            ("u", r"a\b.cbz"),
        ] {
            assert!(BookId::for_stored_book(uuid, name).is_none());
        }
    }

    #[test]
    fn session_only_ids() {
        assert!(BookId::new("gashuu-web:session/a.cbz").is_session_only());
        assert!(!BookId::new("books/uuid/a.cbz").is_session_only());
        assert!(!BookId::new("/m/a.cbz").is_session_only());
    }

    #[test]
    fn derived_title_follows_is_dir() {
        let id = BookId::new("/manga/Series.1997");
        assert_eq!(id.derived_title(true), "Series.1997");
        assert_eq!(id.derived_title(false), "Series");
        assert_eq!(
            BookId::for_stored_book("u", "本.cbz")
                .unwrap()
                .derived_title(false),
            "本"
        );
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            /// Formatting and parsing preserve both stored-book segments.
            #[test]
            fn prop_stored_book_parse_inverts_format(uuid in "[0-9a-f-]{1,36}", name in "[a-z0-9 本][a-z0-9 本.]{0,20}") {
                let id = BookId::for_stored_book(&uuid, &name).unwrap();
                let stored = id.stored_book().unwrap();
                prop_assert_eq!(stored.uuid(), uuid);
                prop_assert_eq!(stored.name(), name);
            }

            /// Book IDs compare equal exactly when their raw strings match, and swapping IDs reverses the ordering.
            #[test]
            fn prop_book_id_order_agrees_with_equality(a in ".{0,40}", b in ".{0,40}") {
                let first = BookId::new(&a);
                let second = BookId::new(&b);
                let order = first.cmp(&second);

                prop_assert_eq!(order == Ordering::Equal, a == b);
                prop_assert_eq!(order, second.cmp(&first).reverse());
                prop_assert_eq!(first.cmp(&BookId::new(&a)), Ordering::Equal);
            }

            /// Book IDs follow path-component order and break ties using the original string.
            #[test]
            fn prop_book_id_order_refines_path_component_order(
                (a, b) in prop_oneof![
                    4 => ("[a-c/ -]{0,8}", "[a-c/ -]{0,8}"),
                    1 => "[a-c/ -]{0,8}".prop_map(|a| (a.clone(), a)),
                    1 => "[a-c -]{1,3}".prop_map(|part| (format!("a//{part}"), format!("a/{part}"))),
                    1 => Just(("a/b".to_owned(), "a -/b".to_owned())),
                ],
            ) {
                let first = BookId::new(&a);
                let second = BookId::new(&b);
                let order = first.cmp(&second);
                let path_order = Path::new(&a).cmp(Path::new(&b));

                prop_assert_eq!(order == Ordering::Equal, first == second);
                prop_assert_eq!(order, second.cmp(&first).reverse());
                if path_order != Ordering::Equal {
                    prop_assert_eq!(order, path_order);
                }
            }
        }
    }

    #[test]
    fn display_is_raw_string() {
        assert_eq!(
            BookId::new("gashuu-web:session/a.cbz").to_string(),
            "gashuu-web:session/a.cbz"
        );
    }
}
