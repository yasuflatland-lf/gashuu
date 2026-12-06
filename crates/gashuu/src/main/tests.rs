use gashuu_core::{LibraryStore, SettingsStore};

#[test]
fn repair_settings_file_rewrites_a_file_with_key_bindings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let legacy = r#"{"version":1,"key_bindings":{"next":["down"],"prev":["up"]},"cache_size":99}"#;
    std::fs::write(&path, legacy).unwrap();
    let boot = super::bootstrap::load_persisted(
        Ok(SettingsStore::new(path.clone())),
        Ok(LibraryStore::new(dir.path().join("library.json"))),
    );
    assert!(boot.load_errs.is_empty());
    assert_eq!(boot.settings.cache_config().capacity(), 99);
    let repaired = std::fs::read_to_string(path).unwrap();
    assert!(!repaired.contains("key_bindings"));
    assert_eq!(repaired, boot.settings.to_json().unwrap());
}
