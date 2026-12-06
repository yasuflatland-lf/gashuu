use super::*;
use crate::i18n::Localizer;
use gashuu_core::Language;

fn en() -> Localizer {
    Localizer::new(Language::En)
}

fn ja() -> Localizer {
    Localizer::new(Language::Ja)
}

#[test]
fn format_notices_reports_a_truncated_listing() {
    let content = NoticesContent {
        skipped: 0,
        skipped_detail: SkippedDetail::None,
        listing_truncated: true,
        leave_save_err: None,
        settings_save_err: None,
        library_save_err: None,
    };

    assert_eq!(
        format_notices(en().loader(), &content),
        vec!["Archive damaged — later pages could not be listed and are missing."]
    );
    assert_eq!(
        format_notices(ja().loader(), &content),
        vec!["アーカイブが破損しています — 以降のページを読み取れず、表示されていません。"]
    );
}

#[test]
fn truncation_notice_precedes_the_skipped_notice() {
    let content = NoticesContent {
        skipped: 2,
        skipped_detail: SkippedDetail::Archive,
        listing_truncated: true,
        leave_save_err: None,
        settings_save_err: None,
        library_save_err: None,
    };
    let notices = format_notices(en().loader(), &content);

    assert_eq!(notices.len(), 2);
    assert_eq!(
        notices[0],
        "Archive damaged — later pages could not be listed and are missing."
    );
    assert_eq!(notices[1], "2 entries skipped (zip-slip or oversized)");
}

#[test]
fn format_notices_omits_truncation_when_the_listing_completed() {
    let content = NoticesContent {
        skipped: 0,
        skipped_detail: SkippedDetail::None,
        listing_truncated: false,
        leave_save_err: None,
        settings_save_err: None,
        library_save_err: None,
    };

    assert!(format_notices(en().loader(), &content).is_empty());
}

#[test]
fn format_notices_reports_a_leave_save_failure_before_the_open_save_failure() {
    for loc in [en(), ja()] {
        let content = NoticesContent {
            skipped: 0,
            skipped_detail: SkippedDetail::None,
            listing_truncated: false,
            leave_save_err: Some("leave failed".to_string()),
            settings_save_err: None,
            library_save_err: Some("open failed".to_string()),
        };

        let notices = format_notices(loc.loader(), &content);

        assert_eq!(notices.len(), 2);
        assert!(notices[0].contains("leave failed"));
        assert!(notices[1].contains("open failed"));
    }
}

#[test]
fn spread_labels_differ_across_languages() {
    for mode in [SpreadMode::Single, SpreadMode::Double, SpreadMode::Auto] {
        assert_ne!(
            spread_label(en().loader(), mode),
            spread_label(ja().loader(), mode),
            "spread_label should differ for {:?}",
            mode
        );
    }
    for dir in [ReadingDirection::Ltr, ReadingDirection::Rtl] {
        assert_ne!(
            direction_label(en().loader(), dir),
            direction_label(ja().loader(), dir),
            "direction_label should differ for {:?}",
            dir
        );
    }
}

#[test]
fn library_count_text_zero_returns_empty() {
    // n == 0 ⇒ "" (the empty-state panel already explains an empty library,
    // so an idle "0 books" would be noise). Both locales return empty.
    for loc in [en(), ja()] {
        let l = loc.loader();
        assert_eq!(
            library_count_text(l, 0),
            "",
            "library_count_text(0) must be empty"
        );
    }
}

#[test]
fn library_count_text_renders_count_per_locale() {
    // n > 0: the count digit must appear, en singular/plural must differ in
    // their unit word, and en != ja.
    let en_one = library_count_text(en().loader(), 1);
    let en_many = library_count_text(en().loader(), 2);
    let ja_one = library_count_text(ja().loader(), 1);
    // Count digit is embedded (guards a dropped { $n } placeholder).
    assert!(
        en_one.contains('1'),
        "en singular must contain 1: {en_one:?}"
    );
    assert!(
        en_many.contains('2'),
        "en plural must contain 2: {en_many:?}"
    );
    assert!(ja_one.contains('1'), "ja must contain 1: {ja_one:?}");
    // English plural select: "1 book" (singular) vs "2 books" (plural).
    assert!(
        en_one.ends_with("book"),
        "en singular must use 'book', got: {en_one:?}"
    );
    assert!(
        en_many.ends_with("books"),
        "en plural must use 'books', got: {en_many:?}"
    );
    // En != Ja for the same count.
    assert_ne!(
        en_one, ja_one,
        "library_count_text must differ between En and Ja"
    );
}

#[test]
fn selection_count_text_zero_returns_mode_label() {
    // Boundary: total == 0 ⇒ "Selection mode" label, not "0 selected". Verified by the
    // result lacking a '0' digit and differing from the (3,3) plain-count form.
    for loc in [en(), ja()] {
        let l = loc.loader();
        let result = selection_count_text(l, 0, 0);
        assert!(
            !result.is_empty(),
            "selection_count_text(0,0) must not be empty"
        );
        // The zero branch must NOT render a bare count digit: the mode label
        // contains no ASCII digit (distinguishes it from "0 selected").
        assert!(
            !result.contains('0'),
            "zero form must not contain a digit '0' (got count form, not mode label): {result:?}"
        );
    }
    // En != Ja (different locale strings)
    assert_ne!(
        selection_count_text(en().loader(), 0, 0),
        selection_count_text(ja().loader(), 0, 0),
        "selection_count_text zero form must differ between En and Ja"
    );
    // Zero form must differ from the plain "N selected" form (total=3, visible=3)
    assert_ne!(
        selection_count_text(en().loader(), 0, 0),
        selection_count_text(en().loader(), 3, 3),
        "selection_count_text zero form must differ from plain count form"
    );
}

#[test]
fn selection_count_text_plain_when_total_equals_visible() {
    // Boundary: total == visible_selected ⇒ plain "N selected" form.
    for loc in [en(), ja()] {
        let l = loc.loader();
        let result = selection_count_text(l, 3, 3);
        assert!(
            !result.is_empty(),
            "selection_count_text(3,3) must not be empty"
        );
        // n=3 must appear in the rendered output (guards against a dropped { $n }
        // placeholder in the ftl template).
        assert!(
            result.contains('3'),
            "plain form must contain count n=3, got: {result:?}"
        );
    }
    // En != Ja
    assert_ne!(
        selection_count_text(en().loader(), 3, 3),
        selection_count_text(ja().loader(), 3, 3),
        "selection_count_text plain form must differ between En and Ja"
    );
    // Plain form must NOT contain the computed m (0 outside) in English.
    let en_plain = selection_count_text(en().loader(), 3, 3);
    assert!(
        !en_plain.contains("outside"),
        "plain form must not mention 'outside', got: {en_plain:?}"
    );
}

#[test]
fn selection_count_text_outside_form_when_total_greater_than_visible() {
    // total > visible_selected: shows the "outside search" form with computed m.
    // total=5, visible_selected=3 ⇒ m = 5 - 3 = 2.
    for loc in [en(), ja()] {
        let l = loc.loader();
        let result = selection_count_text(l, 5, 3);
        assert!(
            !result.is_empty(),
            "selection_count_text outside form must not be empty"
        );
        // m = 2 must appear in the output.
        assert!(
            result.contains('2'),
            "outside form must contain computed m=2, got: {result:?}"
        );
    }
    // En != Ja
    assert_ne!(
        selection_count_text(en().loader(), 5, 3),
        selection_count_text(ja().loader(), 5, 3),
        "selection_count_text outside form must differ between En and Ja"
    );
}

#[test]
fn select_all_label_flips_between_the_two_keys() {
    // false ⇒ "Select all"; true ⇒ "Deselect all"
    for loc in [en(), ja()] {
        let l = loc.loader();
        let select = select_all_label(l, false);
        let deselect = select_all_label(l, true);
        assert!(
            !select.is_empty(),
            "select_all_label(false) must not be empty"
        );
        assert!(
            !deselect.is_empty(),
            "select_all_label(true) must not be empty"
        );
        assert_ne!(
            select, deselect,
            "select and deselect labels must differ within a locale"
        );
    }
    // En != Ja for both keys
    assert_ne!(
        select_all_label(en().loader(), false),
        select_all_label(ja().loader(), false),
        "select_all_label(false) must differ between En and Ja"
    );
    assert_ne!(
        select_all_label(en().loader(), true),
        select_all_label(ja().loader(), true),
        "select_all_label(true) must differ between En and Ja"
    );
}

#[test]
fn page_unavailable_takes_a_zero_based_index() {
    assert!(page_unavailable(en().loader(), 2).contains('3'));
}

#[test]
fn page_decode_error_shows_one_based_page_in_both_locales() {
    assert_eq!(
        page_decode_error(en().loader(), 4),
        "Could not display page 5."
    );
    assert_eq!(
        page_decode_error(ja().loader(), 4),
        "ページ 5 を表示できませんでした。"
    );
}

#[test]
fn every_typed_backend_error_is_localized() {
    let errors = [
        (BackendError::EmptyBook, "no images", "画像"),
        (
            BackendError::FormatDisabled {
                kind: gashuu_core::ArchiveKind::Rar,
            },
            "RAR/CBR support",
            "セーフモードでは RAR/CBR",
        ),
        (BackendError::BookLocked, "Close it there", "別のタブ"),
        (
            BackendError::WorkerUnavailable,
            "Reload the page",
            "再読み込み",
        ),
        (
            BackendError::StorageUnavailable,
            "cannot store books",
            "保存できません",
        ),
        #[cfg(not(target_arch = "wasm32"))]
        (
            BackendError::Missing {
                detail: "Book".into(),
            },
            "volume",
            "ボリューム",
        ),
        #[cfg(target_arch = "wasm32")]
        (
            BackendError::Missing {
                detail: "internal id".into(),
            },
            "browser storage",
            "ブラウザー",
        ),
    ];
    let en = en();
    let ja = ja();
    for (error, english, japanese) in errors {
        let en_text = backend_error_text(en.loader(), &error);
        let ja_text = backend_error_text(ja.loader(), &error);
        assert!(en_text.contains(english), "{en_text}");
        assert!(ja_text.contains(japanese), "{ja_text}");
        assert!(!ja_text.contains(english), "{ja_text}");
        assert_eq!(
            open_error(ja.loader(), &error),
            format!("エラー: {ja_text}")
        );
    }
}

#[test]
fn selection_delete_label_embeds_count_and_ellipsis() {
    // The composed label must contain the count and end with '…' (ellipsis).
    for loc in [en(), ja()] {
        let l = loc.loader();
        let label = selection_delete_label(l, 3);
        assert!(
            label.contains('3'),
            "selection_delete_label must contain count n=3, got: {label:?}"
        );
        assert!(
            label.ends_with('…'),
            "selection_delete_label must end with '…', got: {label:?}"
        );
    }
    // En != Ja (different base word: "Delete" vs "削除")
    assert_ne!(
        selection_delete_label(en().loader(), 1),
        selection_delete_label(ja().loader(), 1),
        "selection_delete_label must differ between En and Ja"
    );
}

#[test]
fn human_size_rolls_over_at_rounding_edges() {
    assert_eq!(human_size(1_048_524), "1023.9 KB");
    assert_eq!(human_size(1_048_525), "1.0 MB");
    assert_eq!(human_size(1_073_689_396), "1.0 GB");
    assert_eq!(human_size(1 << 30), "1.0 GB");
    assert_eq!(human_size(3 << 29), "1.5 GB");
    assert_eq!(human_size(5 << 40), "5120.0 GB");
}

mod props {
    use super::*;

    proptest::proptest! {
        /// Rounding promotes a size at the unit boundary until the largest unit is reached.
        #[test]
        fn prop_human_size_promotes_rounded_units(
            bytes in proptest::prop_oneof![
                0u64..1024,
                1024u64..(1 << 20),
                ((1u64 << 20) - 64)..=((1u64 << 20) + 64),
                ((1u64 << 30) - 60_000)..=((1u64 << 30) + 60_000),
                0u64..(4 << 30),
                proptest::strategy::Just(u64::MAX),
            ],
        ) {
            let display = human_size(bytes);
            let (number, unit) = display.split_once(' ').unwrap();
            let number: f64 = number.parse().unwrap();
            proptest::prop_assert_eq!(unit == "B", bytes < 1024);
            match unit {
                "B" => proptest::prop_assert_eq!(number, bytes as f64),
                "KB" | "MB" => proptest::prop_assert!((1.0..1024.0).contains(&number), "{}", display),
                // GB is the last supported unit even at u64::MAX.
                "GB" => {
                    let gibibytes = bytes as f64 / (1u64 << 30) as f64;
                    proptest::prop_assert!((number - gibibytes).abs() <= 0.051, "{}", display);
                }
                _ => proptest::prop_assert!(false, "unexpected unit in {}", display),
            }
        }
    }
}

#[test]
fn human_size_picks_unit_by_magnitude() {
    // Sub-KB stays in bytes; >=KB and >=MB switch units with one decimal.
    assert_eq!(human_size(0), "0 B");
    assert_eq!(human_size(512), "512 B");
    assert_eq!(human_size(1024), "1.0 KB");
    assert_eq!(human_size(1536), "1.5 KB");
    assert_eq!(human_size(1024 * 1024), "1.0 MB");
    assert_eq!(human_size(3 * 1024 * 1024 / 2), "1.5 MB");
}

#[test]
fn cover_cache_cleared_embeds_count_and_size() {
    // The file count and the human size string must both appear; failure
    // helper non-empty; en/ja differ.
    let report = Some(ClearCacheReport {
        removed_files: 5,
        removed_bytes: 3 * 1024 * 1024 / 2,
    });
    for loc in [en(), ja()] {
        let l = loc.loader();
        let result = cover_cache_cleared(l, report);
        assert!(!result.is_empty(), "cover_cache_cleared must not be empty");
        assert!(
            result.contains('5'),
            "cover_cache_cleared must contain file count 5, got: {result:?}"
        );
        assert!(
            result.contains("1.5 MB"),
            "cover_cache_cleared must contain the human size, got: {result:?}"
        );
    }
    assert_ne!(
        cover_cache_cleared(en().loader(), report),
        cover_cache_cleared(ja().loader(), report),
        "cover_cache_cleared must differ between En and Ja"
    );
}

#[test]
fn cover_cache_cleared_singular_vs_plural_in_english() {
    // English plural select: "cached file" (singular) vs "cached files" (plural).
    let render = |removed_files| {
        cover_cache_cleared(
            en().loader(),
            Some(ClearCacheReport {
                removed_files,
                removed_bytes: 1024,
            }),
        )
    };
    let one = render(1);
    let many = render(2);
    assert!(
        one.contains("cached file ") && !one.contains("cached files"),
        "en singular must use 'file', got: {one:?}"
    );
    assert!(
        many.contains("cached files"),
        "en plural must use 'files', got: {many:?}"
    );
}

#[test]
fn web_cover_cache_clear_shows_status_without_counts() {
    for (loc, expected) in [
        (en(), "Cover cache cleared."),
        (ja(), "カバーキャッシュをクリアしました。"),
    ] {
        assert_eq!(cover_cache_cleared(loc.loader(), None), expected);
        assert!(
            cover_cache_cleared(loc.loader(), Some(ClearCacheReport::default())).contains("0 B")
        );
    }
}

#[test]
fn empty_book_removed_embeds_title_arg() {
    // title must appear in the output; both locales must be non-empty;
    // en must differ from ja.
    for loc in [en(), ja()] {
        let l = loc.loader();
        let result = empty_book_removed(l, "My Manga");
        assert!(!result.is_empty(), "empty_book_removed must not be empty");
        assert!(
            result.contains("My Manga"),
            "empty_book_removed must contain title, got: {result:?}"
        );
    }
    assert_ne!(
        empty_book_removed(en().loader(), "My Manga"),
        empty_book_removed(ja().loader(), "My Manga"),
        "empty_book_removed must differ between En and Ja"
    );
}
