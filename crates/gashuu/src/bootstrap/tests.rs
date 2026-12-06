use super::*;

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn load_or_default_returns_loaded_value_and_records_no_notice() {
    let mut errs: Vec<String> = Vec::new();
    let store = SettingsStore::new(std::path::PathBuf::from("unused-settings.json"));
    let value: u32 = load_or_default(
        "settings",
        Ok(&store),
        |_| Ok(42),
        SettingsStore::quarantine,
        &mut errs,
    );
    assert_eq!(value, 42);
    assert!(errs.is_empty(), "a successful load records no notice");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn load_or_default_falls_back_to_default_and_records_labelled_notice_on_err() {
    let mut errs: Vec<String> = Vec::new();
    let error = CoreError::NoDataDir;
    let value: u32 = load_or_default::<u32, LibraryStore>(
        "library",
        Err(&error),
        |_| Ok(42),
        LibraryStore::quarantine,
        &mut errs,
    );
    assert_eq!(
        value,
        u32::default(),
        "a recoverable failure yields the type's default"
    );
    // The notice is the label with the error detail appended (derived from the
    // error's own Display, so this pins the format, not the wording).
    assert_eq!(errs, vec![format!("library ({})", CoreError::NoDataDir)]);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn settings_load_failure_quarantines_the_file_and_notes_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let original = br#"{"version":99,"future_field":"keep me"}"#;
    std::fs::write(&path, original).unwrap();
    let store = SettingsStore::new(path.clone());
    let error = store.load().unwrap_err();
    let load_errs = [quarantine_load_failure(
        "settings",
        store.quarantine(1_700_000_000),
        &error,
    )];

    let destination = dir.path().join("settings.json.corrupt-1700000000");
    assert!(!path.exists());
    assert_eq!(std::fs::read(&destination).unwrap(), original);
    assert!(load_errs[0].contains("settings.json.corrupt-1700000000"));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn library_load_failure_quarantines_and_notes_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.json");
    let original = b"not json";
    std::fs::write(&path, original).unwrap();
    let store = LibraryStore::new(path.clone());
    let mut errs = Vec::new();

    let library = load_or_default(
        "library",
        Ok(&store),
        LibraryStore::load,
        LibraryStore::quarantine,
        &mut errs,
    );

    assert!(library.books().is_empty());
    assert!(library.last_opened().is_none());
    assert!(!path.exists());
    let mut entries = std::fs::read_dir(dir.path()).unwrap();
    let destination = entries.next().unwrap().unwrap().path();
    assert!(entries.next().is_none());
    let name = destination.file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with("library.json.corrupt-"));
    assert_eq!(errs.len(), 1);
    assert!(errs[0].contains(name));
    assert_eq!(std::fs::read(&destination).unwrap(), original);
}

/// Startup self-heal, case 1 of 3: a first run has no `settings.json`, and the
/// repair must not create one — the first real save does that.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn repair_settings_file_leaves_a_missing_file_alone() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    let store = SettingsStore::new(path.clone());
    let mut errs: Vec<String> = Vec::new();

    repair_settings_file_if_needed(Some(&store), &Settings::default(), &mut errs);

    assert!(!path.exists(), "a first run must not write settings.json");
    assert!(errs.is_empty(), "a first run records no notice");
}

/// Case 2 of 3: a file that already matches the canonical serialization is not
/// rewritten, so a clean launch performs no settings write at all.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn repair_settings_file_leaves_a_canonical_file_untouched() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    let store = SettingsStore::new(path.clone());
    let settings = Settings::default();
    let canonical = settings.to_json().expect("canonical settings json");
    std::fs::write(&path, &canonical).expect("seed a canonical file");
    let before = std::fs::metadata(&path).expect("metadata").modified().ok();
    let mut errs: Vec<String> = Vec::new();

    repair_settings_file_if_needed(Some(&store), &settings, &mut errs);

    assert_eq!(
        std::fs::read_to_string(&path).expect("read back"),
        canonical
    );
    assert_eq!(
        std::fs::metadata(&path).expect("metadata").modified().ok(),
        before,
        "a matching file must not be rewritten"
    );
    assert!(errs.is_empty());
}

/// Case 3 of 3: a file whose bytes diverge from the loaded settings (corrupt, or
/// out-of-bounds values `normalize` repaired in memory) is rewritten in place at
/// startup, so a crash before the next clean exit cannot lose the repair.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn repair_settings_file_rewrites_a_divergent_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    let store = SettingsStore::new(path.clone());
    let settings = Settings::default();
    std::fs::write(&path, b"{ this is not settings json").expect("seed a corrupt file");
    let mut errs: Vec<String> = Vec::new();

    repair_settings_file_if_needed(Some(&store), &settings, &mut errs);

    assert_eq!(
        std::fs::read_to_string(&path).expect("read back"),
        settings.to_json().expect("canonical settings json"),
        "a divergent file is repaired to the canonical serialization"
    );
    assert!(errs.is_empty(), "a successful repair records no notice");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn quarantine_failure_still_yields_a_plain_notice() {
    let error = CoreError::NoConfigDir;

    for outcome in [Ok(None), Err(std::io::Error::other("rename failed").into())] {
        let notice = quarantine_load_failure("settings", outcome, &error);
        assert_eq!(notice, format!("settings ({error})"));
    }
}

#[test]
fn demo_cleanup_leaves_opfs_and_desktop_ids_alone() {
    let demo = gashuu_core::BookId::new("gashuu-web:s/a.cbz");
    let stored = gashuu_core::BookId::new("books/uuid/a.cbz");
    let desktop = gashuu_core::BookId::new("/manga/a.cbz");
    assert!(is_session_only_id(&demo));
    assert!(!is_session_only_id(&stored));
    assert!(!is_session_only_id(&desktop));
    let mut library = Library::new();
    library.add(demo, "Demo".into());
    library.add(stored.clone(), "Stored".into());
    assert!(remove_demo_entries(&mut library));
    assert_eq!(library.books().len(), 1);
    assert_eq!(library.books()[0].id(), &stored);
    assert!(!remove_demo_entries(&mut library));
}
