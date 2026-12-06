//! Persistent library serialization.

use crate::library::{Book, Library};
use crate::persist;
use crate::{BookId, CoreError, DocumentStore, PersistedDocument, LIBRARY_KEY};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;

/// On-disk library schema version.
pub const LIBRARY_VERSION: u32 = 1;

/// The on-disk library document. Owns the complete serialized schema in one
/// place so a new top-level field can no longer be silently omitted: every
/// field's omission rule (e.g. `last_opened`'s `skip_serializing_if`) is the
/// derived `Serialize` behavior `to_json` actually uses.
#[derive(Serialize)]
struct LibraryDocument<'a> {
    version: u32,
    books: &'a [Book],
    #[serde(skip_serializing_if = "Option::is_none")]
    last_opened: Option<&'a BookId>,
}

#[derive(Deserialize)]
struct LibraryRecord {
    #[serde(default)]
    books: Vec<Book>,
    #[serde(default)]
    last_opened: Option<BookId>,
}

/// Repository for a library document stored as a JSON blob.
pub type LibraryStore = DocumentStore<Library>;

impl PersistedDocument for Library {
    const KEY: &'static str = LIBRARY_KEY;
    const WHAT: &'static str = "library";
    const VERSION: u32 = LIBRARY_VERSION;
    const MIGRATIONS: &'static [fn(&mut Value)] = &[migrate_v0_to_v1];

    fn absent() -> Self {
        Self::new()
    }

    fn json_error(error: serde_json::Error) -> CoreError {
        CoreError::Library(error)
    }

    fn from_current(value: Value) -> Result<Self, serde_json::Error> {
        let record: LibraryRecord = serde_json::from_value(value)?;
        let mut library = Self::from_parts(record.books, record.last_opened);
        // Repair legacy desktop paths before target-independent shelf normalization.
        #[cfg(not(target_arch = "wasm32"))]
        library.recanonicalize_and_merge();
        library.normalize();
        Ok(library)
    }

    fn to_pretty_json(&self) -> Result<String, serde_json::Error> {
        let document = LibraryDocument {
            version: Self::VERSION,
            books: self.books(),
            last_opened: self.last_opened(),
        };
        serde_json::to_string_pretty(&document)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn default_dir() -> Result<PathBuf, CoreError> {
        crate::platform_dirs::data_dir()
    }
}

impl Library {
    /// Serialize to pretty JSON with the on-disk schema version.
    pub fn to_json(&self) -> Result<String, CoreError> {
        persist::encode(self)
    }

    /// Parse JSON, migrating older schema versions to the current shape.
    pub fn from_json(json: &str) -> Result<Self, CoreError> {
        persist::decode(json)
    }
}

/// Version 0 documents may omit `books`.
fn migrate_v0_to_v1(value: &mut Value) {
    if value.get("books").is_none() {
        value["books"] = serde_json::json!([]);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "library_store/tests.rs"]
mod tests;
