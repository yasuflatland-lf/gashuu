//! Versioned JSON document persistence through the `BlobStore` port.
//!
//! Each document declares its schema and storage policy in `PersistedDocument`.
//! The shared decoder checks the root and version before migration or
//! deserialization. The repository handles blob I/O for both documents.

#[cfg(not(target_arch = "wasm32"))]
use crate::FsBlobStore;
use crate::{BlobStore, CoreError, Library, Settings};
use serde_json::Value;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::{fmt, io, marker::PhantomData, sync::Arc};

mod sealed {
    pub trait Sealed {}
}

impl sealed::Sealed for Settings {}
impl sealed::Sealed for Library {}

/// A versioned JSON document stored under one blob key.
pub trait PersistedDocument: sealed::Sealed + Sized {
    const KEY: &'static str;
    const WHAT: &'static str;
    const VERSION: u32;
    /// `MIGRATIONS[v]` upgrades a version-v document to v + 1.
    /// The table has exactly `VERSION` entries.
    const MIGRATIONS: &'static [fn(&mut Value)];

    /// The value an absent blob loads as.
    fn absent() -> Self;
    /// Wrap a JSON error with the document's error variant.
    fn json_error(error: serde_json::Error) -> CoreError;
    /// Build from a current-version value and restore invariants.
    fn from_current(value: Value) -> Result<Self, serde_json::Error>;
    /// Serialize pretty JSON in the on-disk shape.
    fn to_pretty_json(&self) -> Result<String, serde_json::Error>;
    /// Desktop directory of the blob store holding this document.
    #[cfg(not(target_arch = "wasm32"))]
    fn default_dir() -> Result<PathBuf, CoreError>;
}

pub(crate) fn decode<D: PersistedDocument>(json: &str) -> Result<D, CoreError> {
    let parsed = parse_versioned_object(json, D::VERSION, |value, from| {
        run_migrations(value, from, D::MIGRATIONS)
    })
    .map_err(D::json_error)?;

    match parsed {
        VersionedDocument::Ready(value) => D::from_current(value).map_err(D::json_error),
        VersionedDocument::FromFuture { found } => Err(CoreError::FutureSchema {
            what: D::WHAT,
            found,
            supported: D::VERSION,
        }),
    }
}

pub(crate) fn encode<D: PersistedDocument>(doc: &D) -> Result<String, CoreError> {
    doc.to_pretty_json().map_err(D::json_error)
}

/// Apply each outstanding migration and stamp the resulting schema version.
fn run_migrations(mut value: Value, from: u32, steps: &[fn(&mut Value)]) -> Value {
    for step in &steps[from as usize..] {
        step(&mut value);
    }
    value["version"] = serde_json::json!(steps.len());
    value
}

/// Repository for one versioned JSON document stored as a blob.
pub struct DocumentStore<D> {
    blobs: Arc<dyn BlobStore>,
    key: String,
    _doc: PhantomData<fn() -> D>,
}

impl<D> fmt::Debug for DocumentStore<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DocumentStore")
            .field("key", &self.key)
            .finish()
    }
}

impl<D: PersistedDocument> DocumentStore<D> {
    /// Use the document's key in the supplied blob store.
    pub fn with_blob_store(blobs: Arc<dyn BlobStore>) -> Self {
        Self {
            blobs,
            key: D::KEY.to_owned(),
            _doc: PhantomData,
        }
    }

    /// Test-support constructor for a store at an explicit path.
    ///
    /// # Panics
    ///
    /// The path must end in a UTF-8 file name.
    #[cfg(all(any(test, feature = "testing"), not(target_arch = "wasm32")))]
    pub fn new(path: PathBuf) -> Self {
        let (blobs, key) = FsBlobStore::for_file(&path);
        Self {
            blobs: Arc::new(blobs),
            key,
            _doc: PhantomData,
        }
    }

    /// Resolve the document's OS directory without creating it.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn default_location() -> Result<Self, CoreError> {
        Ok(Self::with_blob_store(Arc::new(FsBlobStore::new(
            D::default_dir()?,
        ))))
    }

    fn read_text(&self) -> Result<Option<String>, CoreError> {
        let Some(bytes) = self.blobs.read(&self.key)? else {
            return Ok(None);
        };
        let text = String::from_utf8(bytes).map_err(|_| {
            CoreError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "stream did not contain valid UTF-8",
            ))
        })?;
        Ok(Some(text))
    }

    /// Load the document or its default value if the blob is absent.
    pub fn load(&self) -> Result<D, CoreError> {
        match self.read_text()? {
            Some(json) => decode(&json),
            None => Ok(D::absent()),
        }
    }

    /// Atomically replace the stored document.
    pub fn save(&self, doc: &D) -> Result<(), CoreError> {
        self.blobs.write_atomic(&self.key, encode(doc)?.as_bytes())
    }

    /// Move the blob aside and return its destination label if present.
    pub fn quarantine(&self, now_secs: u64) -> Result<Option<String>, CoreError> {
        self.blobs.quarantine(&self.key, now_secs)
    }
}

impl DocumentStore<Settings> {
    /// Raw stored text for startup repair. An absent blob returns `Ok(None)`.
    /// Invalid UTF-8 returns an I/O error of kind `InvalidData`.
    pub fn stored_text(&self) -> Result<Option<String>, CoreError> {
        self.read_text()
    }
}

/// Outcome of parsing a versioned-object document.
enum VersionedDocument {
    /// Stored version <= current: ready to deserialize (already migrated if older).
    Ready(serde_json::Value),
    /// Stored version > current. Decode reports a schema error before
    /// deserialization, which would drop fields this build cannot read.
    FromFuture { found: u32 },
}

/// Parse a versioned-object JSON document: reject a non-object root, resolve the
/// schema `version` (truncating-cast-safe), migrate an older document, and report
/// a document from a future version without deserializing it.
fn parse_versioned_object(
    json: &str,
    current: u32,
    migrate: impl Fn(serde_json::Value, u32) -> serde_json::Value,
) -> Result<VersionedDocument, serde_json::Error> {
    let value: serde_json::Value = serde_json::from_str(json)?;
    if !value.is_object() {
        // Reject non-object roots (`5`, `[]`, `"x"`, …) that would panic `migrate`. Deserialize
        // into a Map (not `from_value::<T>`, whose `#[serde(default)]` fields would mask it).
        let err = serde_json::from_value::<serde_json::Map<String, serde_json::Value>>(value)
            .unwrap_err();
        return Err(err);
    }
    // Checked conversion, not a truncating `as u32`: a crafted `> u32::MAX` version is
    // treated as unknown (0) rather than wrapping small and triggering a bad migration.
    let from = value
        .get("version")
        .and_then(|v| v.as_u64())
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0);
    Ok(match from.cmp(&current) {
        std::cmp::Ordering::Less => VersionedDocument::Ready(migrate(value, from)),
        std::cmp::Ordering::Equal => VersionedDocument::Ready(value),
        std::cmp::Ordering::Greater => VersionedDocument::FromFuture { found: from },
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{MemoryBlobStore, LIBRARY_VERSION, SETTINGS_KEY, SETTINGS_VERSION};
    use serde_json::json;

    pub(crate) fn migrate_document<D: PersistedDocument>(value: Value, from: u32) -> Value {
        run_migrations(value, from, D::MIGRATIONS)
    }

    #[test]
    fn decode_maps_a_future_version_for_both_documents() {
        assert!(matches!(
            decode::<Settings>(r#"{"version":2}"#),
            Err(CoreError::FutureSchema {
                what: "settings",
                found: 2,
                supported: 1,
            })
        ));
        assert!(matches!(
            decode::<Library>(r#"{"version":2,"books":[]}"#),
            Err(CoreError::FutureSchema {
                what: "library",
                found: 2,
                supported: 1,
            })
        ));
    }

    #[test]
    fn run_migrations_runs_steps_from_the_stored_version() {
        fn append_a(value: &mut Value) {
            value["trail"].as_array_mut().unwrap().push(json!("a"));
        }

        fn append_b(value: &mut Value) {
            value["trail"].as_array_mut().unwrap().push(json!("b"));
        }

        let steps: &[fn(&mut Value)] = &[append_a, append_b];
        let from_zero = run_migrations(json!({"version": 0, "trail": []}), 0, steps);
        assert_eq!(from_zero["trail"], json!(["a", "b"]));
        assert_eq!(from_zero["version"], json!(2));

        let from_one = run_migrations(json!({"version": 1, "trail": []}), 1, steps);
        assert_eq!(from_one["trail"], json!(["b"]));
        assert_eq!(from_one["version"], json!(2));
    }

    #[test]
    fn migration_tables_cover_every_version() {
        assert_eq!(Settings::MIGRATIONS.len(), SETTINGS_VERSION as usize);
        assert_eq!(Library::MIGRATIONS.len(), LIBRARY_VERSION as usize);
    }

    #[test]
    fn document_store_absent_blob_loads_the_absent_document() {
        let blobs = Arc::new(MemoryBlobStore::new());
        let library = DocumentStore::<Library>::with_blob_store(blobs.clone());
        let settings = DocumentStore::<Settings>::with_blob_store(blobs);

        assert_eq!(
            library.load().unwrap().to_json().unwrap(),
            Library::absent().to_json().unwrap(),
        );
        assert_eq!(settings.load().unwrap(), Settings::absent());
    }

    #[test]
    fn document_store_invalid_utf8_is_invalid_data() {
        let blobs = Arc::new(MemoryBlobStore::new());
        blobs.write_atomic(SETTINGS_KEY, &[0xff]).unwrap();
        let store = DocumentStore::<Settings>::with_blob_store(blobs);

        assert!(matches!(
            store.load(),
            Err(CoreError::Io(error)) if error.kind() == std::io::ErrorKind::InvalidData
        ));
    }

    mod props {
        use super::*;
        use proptest::prelude::*;
        use serde_json::{json, Value};
        use std::cell::Cell;

        fn version_input() -> impl Strategy<Value = (u32, Option<Value>)> {
            (1u32..=5).prop_flat_map(|current| {
                let u32_max = u64::from(u32::MAX);
                let unsigned = prop_oneof![
                    0..=u64::from(current) + 3,
                    u32_max - 1..=u32_max + 1,
                    Just(u32_max + 3),
                    Just(u64::MAX),
                    any::<u64>(),
                ];
                let version = prop_oneof![
                    Just(None),
                    prop::sample::select(vec![json!(-1), json!(1.5), json!("2"), json!(null)])
                        .prop_map(Some),
                    unsigned.prop_map(|version| Some(json!(version))),
                ];
                (Just(current), version)
            })
        }

        proptest! {
            /// C2-27: Versioned objects migrate only when their effective version is older.
            /// Replaces `non_object_root_errors_without_panicking`, `older_version_is_migrated`,
            /// `missing_version_is_treated_as_zero_and_migrated`,
            /// `huge_version_is_treated_as_unknown_and_migrated`,
            /// `current_version_is_returned_untouched`, and
            /// `future_version_is_reported_and_not_migrated`.
            #[test]
            fn prop_versioned_object_routes_by_effective_version(
                (current, version) in version_input(),
                payload in any::<u32>(),
            ) {
                let mut original = json!({"payload": payload});
                let effective = version.as_ref()
                    .and_then(Value::as_u64)
                    .map_or(0, |version| u32::try_from(version).unwrap_or(0));
                if let Some(version) = version {
                    original["version"] = version;
                }

                let calls = Cell::new(0);
                let parsed = parse_versioned_object(&original.to_string(), current, |mut value, from| {
                    calls.set(calls.get() + 1);
                    value["migrated_from"] = json!(from);
                    value["version"] = json!(current);
                    value
                }).unwrap();
                let actual = match parsed {
                    VersionedDocument::Ready(value) => Ok(value),
                    VersionedDocument::FromFuture { found } => Err(found),
                };

                let mut expected = original;
                if effective < current {
                    expected["migrated_from"] = json!(effective);
                    expected["version"] = json!(current);
                }
                let expected = if effective > current { Err(effective) } else { Ok(expected) };
                prop_assert_eq!(actual, expected);
                prop_assert_eq!(calls.get(), u32::from(effective < current));

                for root in [json!(payload), json!([payload]), json!(payload.to_string()), json!(true), Value::Null] {
                    let result = parse_versioned_object(&root.to_string(), current, |_, _| {
                        panic!("a non-object must never reach migration");
                    });
                    prop_assert!(result.is_err(), "expected a parse error for {root}");
                }
            }
        }
    }

    #[test]
    fn invalid_json_propagates_the_parse_error() {
        assert!(parse_versioned_object("{ not json", 2, |value, _| value).is_err());
    }
}
