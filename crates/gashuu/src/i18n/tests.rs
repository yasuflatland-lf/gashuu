use super::*;
use fluent_syntax::ast::{Entry, Resource};
use fluent_syntax::parser::parse;
use gashuu_core::Language;
use std::collections::HashMap;

#[cfg(not(target_arch = "wasm32"))]
mod web_font_subset {
    use std::collections::BTreeSet;

    const SUBSET_CODEPOINTS: &str = include_str!("../../web/fonts/subset-codepoints.txt");

    #[test]
    fn ja_catalog_characters_are_in_web_font_subset() {
        let catalog = include_str!("../../i18n/ja/gashuu.ftl");
        let codepoints: BTreeSet<_> = SUBSET_CODEPOINTS.lines().collect();
        let characters: BTreeSet<_> = catalog
            .chars()
            .filter(|character| !character.is_ascii())
            .collect();
        assert!(
            !characters.is_empty(),
            "Japanese catalog has no non-ASCII characters"
        );
        for character in characters {
            let codepoint = format!("U+{:04X}", u32::from(character));
            assert!(
                    codepoints.contains(codepoint.as_str()),
                    "Japanese catalog character {character:?} ({codepoint}) is missing from the web font subset. Run bash scripts/subset-web-font.sh."
                );
        }
    }

    #[test]
    fn subset_codepoints_include_kana_and_cjk_punctuation() {
        for codepoint in ["U+3042", "U+30A2", "U+3001", "U+300C", "U+FF10"] {
            assert!(
                SUBSET_CODEPOINTS.lines().any(|line| line == codepoint),
                "web font subset is missing {codepoint}"
            );
        }
    }
}

// ---- helpers ------------------------------------------------------

/// Resolve a no-arg message from the loader for the given language.
fn get(localizer: &Localizer, id: &str) -> String {
    localizer.loader.get(id)
}

/// Resolve a message with args for the given language.
fn get_args(localizer: &Localizer, id: &str, args: HashMap<&str, String>) -> String {
    // Convert HashMap<&str, String> to HashMap<&str, &str> for the loader.
    let args_ref: HashMap<&str, &str> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
    localizer.loader.get_args(id, args_ref)
}

/// Parse an embedded .ftl source into an AST, panicking on a parse error.
fn parse_ftl(src: &str) -> Resource<&str> {
    parse(src).expect(".ftl failed to parse")
}

/// Collect message IDs from an AST in source order, so callers can detect
/// duplicates (a set alone would silently absorb them).
fn message_ids<'a>(ast: &'a Resource<&'a str>) -> Vec<&'a str> {
    ast.body
        .iter()
        .filter_map(|entry| match entry {
            Entry::Message(m) => Some(m.id.name),
            _ => None,
        })
        .collect()
}

// ---- test 1: all FTL IDs present in every locale -----------------

/// Parses both .ftl files and asserts that the message-ID sets are equal in
/// both directions. Catches missing translations in non-fallback locales
/// at CI time — before fl!() can hide the gap behind a silent En fallback.
///
/// Also asserts that neither file contains duplicate message IDs.  Fluent's
/// runtime silently last-wins on duplicates; the parser does not error, so
/// this guard must be explicit.
#[test]
fn all_ftl_ids_present_in_every_locale() {
    use std::collections::BTreeSet;

    let en_ast = parse_ftl(include_str!("../../i18n/en/gashuu.ftl"));
    let ja_ast = parse_ftl(include_str!("../../i18n/ja/gashuu.ftl"));

    // Collect IDs as Vecs so duplicates remain visible before deduping.
    let en_ids = message_ids(&en_ast);
    let ja_ids = message_ids(&ja_ast);

    // Duplicate-ID guard: Vec length must equal set length per file.
    let en_set: BTreeSet<&str> = en_ids.iter().copied().collect();
    let ja_set: BTreeSet<&str> = ja_ids.iter().copied().collect();

    assert_eq!(
        en_ids.len(),
        en_set.len(),
        "duplicate message ID in en/gashuu.ftl"
    );
    assert_eq!(
        ja_ids.len(),
        ja_set.len(),
        "duplicate message ID in ja/gashuu.ftl"
    );

    // IDs in En but missing from Ja
    let missing_in_ja: Vec<&&str> = en_set.difference(&ja_set).collect();
    // IDs in Ja but missing from En
    let missing_in_en: Vec<&&str> = ja_set.difference(&en_set).collect();

    assert!(
        missing_in_ja.is_empty(),
        "IDs present in En but missing from Ja: {:?}",
        missing_in_ja
    );
    assert!(
        missing_in_en.is_empty(),
        "IDs present in Ja but missing from En: {:?}",
        missing_in_en
    );
}

/// Both catalogs require top-level message values. Japanese values must
/// differ from their English counterparts unless the ID is allowlisted.
#[test]
fn every_ja_message_differs_from_en_except_allowlisted_ids() {
    // The current catalogs have no intentionally identical message patterns.
    const SAME_IN_BOTH: &[&str] = &[];

    let en = parse_ftl(include_str!("../../i18n/en/gashuu.ftl"));
    let ja = parse_ftl(include_str!("../../i18n/ja/gashuu.ftl"));
    assert_ja_message_patterns_differ(&en, &ja, SAME_IN_BOTH);
}

#[test]
#[should_panic(expected = "ja message 'example' has no top-level value")]
fn attribute_only_ja_message_fails_even_when_allowlisted() {
    let en = parse_ftl("example = Open\n");
    let ja = parse_ftl("example =\n    .label = 開く\n");
    assert_ja_message_patterns_differ(&en, &ja, &["example"]);
}

fn assert_ja_message_patterns_differ(
    en: &Resource<&str>,
    ja: &Resource<&str>,
    same_in_both: &[&str],
) {
    let en_patterns: HashMap<_, _> = en
        .body
        .iter()
        .filter_map(|entry| match entry {
            Entry::Message(message) => {
                let id = message.id.name;
                let pattern = message
                    .value
                    .as_ref()
                    .unwrap_or_else(|| panic!("en message '{id}' has no top-level value"));
                Some((id, pattern))
            }
            _ => None,
        })
        .collect();

    for entry in &ja.body {
        if let Entry::Message(message) = entry {
            let id = message.id.name;
            let pattern = message
                .value
                .as_ref()
                .unwrap_or_else(|| panic!("ja message '{id}' has no top-level value"));
            if !same_in_both.contains(&id) {
                assert_ne!(
                    pattern, en_patterns[id],
                    "Japanese message '{id}' matches the English pattern"
                );
            }
        }
    }
}

// ---- test 2: Ja spread vocabulary ---------------------------------

/// Verifies that the Ja catalog uses the same spread-mode vocabulary for
/// the settings dialog (`settings-spread-*`) and the viewer status line
/// (`viewer-spread-*`). Two screens, one vocabulary.
/// Mirrors messages.rs::japanese_labels_match_the_po_vocabulary.
#[test]
fn ja_catalog_pins_spread_vocabulary() {
    let loc = Localizer::new(Language::Ja);

    // Settings section
    assert_eq!(get(&loc, "settings-spread-single"), "単ページ");
    assert_eq!(get(&loc, "settings-spread-double"), "見開き");
    assert_eq!(get(&loc, "settings-spread-auto"), "自動");

    // Viewer status line — same terms
    assert_eq!(get(&loc, "viewer-spread-single"), "単ページ");
    assert_eq!(get(&loc, "viewer-spread-double"), "見開き");
    assert_eq!(get(&loc, "viewer-spread-auto"), "自動");
}

// ---- test 3: parameterized messages embed arguments ---------------

/// Exercises the loader-level get_args API with non-trivial arguments
/// for both locales, and asserts that set_use_isolating(false) holds
/// (no bidi isolation marks in the formatted output).
#[test]
fn parameterized_messages_embed_arguments() {
    // Bidi isolation marks inserted when set_use_isolating is true.
    const FSI: char = '\u{2068}';
    const PDI: char = '\u{2069}';

    for lang in [Language::En, Language::Ja] {
        let loc = Localizer::new(lang);

        // notice-entries-skipped: n=42, detail="" (no archive suffix)
        {
            let mut args = HashMap::new();
            args.insert("n", "42".to_string());
            args.insert("detail", String::new());
            let result = get_args(&loc, "notice-entries-skipped", args);
            assert!(
                result.contains("42"),
                "lang={lang:?}: 'notice-entries-skipped' should contain '42', got: {result:?}"
            );
            // No bidi isolation marks — set_use_isolating(false) must hold.
            assert!(
                !result.contains(FSI),
                "lang={lang:?}: FSI isolation mark found in {result:?}"
            );
            assert!(
                !result.contains(PDI),
                "lang={lang:?}: PDI isolation mark found in {result:?}"
            );
        }

        // stepper-decrease label: En "Decrease { $label }" (embedded anywhere);
        // Ja "{ $label }を減らす" (label first, result ends with "を減らす").
        {
            let label = match lang {
                Language::En => "Cache size in pages".to_string(),
                Language::Ja => "キャッシュサイズ（ページ数）".to_string(),
            };
            let mut args = HashMap::new();
            args.insert("label", label.clone());
            let result = get_args(&loc, "stepper-decrease", args);

            assert!(
                result.contains(&label),
                "lang={lang:?}: 'stepper-decrease' should contain the label, got: {result:?}"
            );
            match lang {
                Language::En => {
                    // English: "Decrease <label>"
                    assert!(
                        result.starts_with("Decrease"),
                        "En 'stepper-decrease' should start with 'Decrease', got: {result:?}"
                    );
                }
                Language::Ja => {
                    // Japanese: "<label>を減らす"
                    assert!(
                        result.ends_with("を減らす"),
                        "Ja 'stepper-decrease' should end with 'を減らす', got: {result:?}"
                    );
                }
            }

            // No bidi isolation marks.
            assert!(
                !result.contains(FSI),
                "lang={lang:?}: FSI found in stepper-decrease output {result:?}"
            );
            assert!(
                !result.contains(PDI),
                "lang={lang:?}: PDI found in stepper-decrease output {result:?}"
            );
        }
    }
}

// ---- test 4: shortcuts-help line counts match ---------------------

/// Asserts that the En and Ja `shortcuts-help` values have the same number
/// of lines. Mirrors messages.rs::key_bindings_help_is_translated_with_matching_shape.
#[test]
fn shortcuts_help_line_counts_match_across_locales() {
    let en_loc = Localizer::new(Language::En);
    let ja_loc = Localizer::new(Language::Ja);

    let en_text = get(&en_loc, "shortcuts-help");
    let ja_text = get(&ja_loc, "shortcuts-help");

    let en_lines = en_text.lines().count();
    let ja_lines = ja_text.lines().count();

    assert_eq!(
        en_lines, ja_lines,
        "shortcuts-help line count mismatch: En={en_lines}, Ja={ja_lines}\n\
             En:\n{en_text}\n---\nJa:\n{ja_text}"
    );
}

// ---- test 5a: shortcuts-help byte-identical to legacy catalog -----

/// Asserts that the Fluent `shortcuts-help` output is byte-identical to the
/// historical `messages.rs::msg_key_bindings_help` arms for both languages.
/// Those arms are pinned here as literals so the guarantee survives the
/// deletion of `messages.rs`.
///
/// Empirically verifies that:
/// (a) Fluent's block-value indentation stripping produces the same
///     2-space-indented text as the legacy static string arms.
/// (b) Blank lines between sections are preserved (Fluent gotcha: blank
///     continuation lines in block values are kept verbatim, not dropped).
#[test]
fn shortcuts_help_matches_legacy_catalog_byte_for_byte() {
    // The pre-Fluent `messages.rs::msg_key_bindings_help` arms, verbatim.
    let legacy_en = "\
Navigation:
  Space = next page    Backspace = previous page
  Arrows follow the reading direction (LTR: \u{2192} next; RTL: \u{2190} next)

Modes:
  D = spread (single \u{2192} double \u{2192} auto)
  R = reading direction (LTR / RTL)
  C = cover layout (standalone / paired)

Zoom & fit:
  + / - = zoom in / out    0 = reset view    1 = actual size    f = cycle fit

View:
  T = toggle thumbnail strip

Library:
  Up / Esc = return to the library

Selection:
  x = enter selection mode    Space = toggle focused
  Cmd/Ctrl+A = select all visible / deselect all
  Delete / Backspace = delete selected books
  Esc = exit selection mode";
    let legacy_ja = "\
ナビゲーション:
  Space = 次のページ    Backspace = 前のページ
  矢印キーは読む方向に従います (左から右: \u{2192} が次 / 右から左: \u{2190} が次)

モード:
  D = ページ表示 (単ページ \u{2192} 見開き \u{2192} 自動)
  R = 読む方向 (左から右 / 右から左)
  C = 表紙レイアウト (単独 / ペア)

ズームとフィット:
  + / - = ズームイン / アウト    0 = 表示リセット    1 = 原寸    f = フィット切替

表示:
  T = サムネイル一覧の表示切替

ライブラリ:
  Up / Esc = ライブラリに戻る

選択:
  x = 選択モードへ    Space = 選択を切替
  Cmd/Ctrl+A = 表示中をすべて選択 / すべて解除
  Delete / Backspace = 選択した本を削除
  Esc = 選択モードを終了";
    for lang in [Language::En, Language::Ja] {
        let loc = Localizer::new(lang);
        let fluent_text = get(&loc, "shortcuts-help");
        let legacy_text = match lang {
            Language::En => legacy_en,
            Language::Ja => legacy_ja,
        };

        assert_eq!(
            fluent_text,
            legacy_text,
            "lang={lang:?}: Fluent 'shortcuts-help' does not match the legacy arm.\n\
                 Fluent ({} chars):\n{fluent_text:?}\n\
                 Legacy ({} chars):\n{legacy_text:?}",
            fluent_text.len(),
            legacy_text.len()
        );
    }
}

// ---- test 5b: leading space / full-width-paren detail preserved ---

/// Pins the exact byte value of `notice-skipped-detail-archive` for both
/// locales. English uses the `{" "}` placeable to preserve a historical
/// leading space; Japanese uses full-width parens with no separator.
/// This test verifies the {" "} placeable + isolation-off interaction.
#[test]
fn skipped_detail_preserves_leading_space() {
    let en_loc = Localizer::new(Language::En);
    let ja_loc = Localizer::new(Language::Ja);

    let en_result = get(&en_loc, "notice-skipped-detail-archive");
    let ja_result = get(&ja_loc, "notice-skipped-detail-archive");

    assert_eq!(
        en_result, " (zip-slip or oversized)",
        "En 'notice-skipped-detail-archive' must begin with a space, got: {en_result:?}"
    );
    assert_eq!(
        ja_result, "（zip-slip または上限超過）",
        "Ja 'notice-skipped-detail-archive' mismatch, got: {ja_result:?}"
    );
}

// ---- test 5c: already-in-library em-dash preserved ---------------

/// Asserts that `notice-already-in-library` is byte-identical to the
/// historical strings (pinned here as literals, including the em dash
/// U+2014) for both locales. These literals are the pre-Fluent
/// `messages.rs::msg_already_in_library` arms, kept here so the byte-for-byte
/// guarantee survives the deletion of `messages.rs`.
#[test]
fn already_in_library_preserves_em_dash() {
    let expected = |lang: Language| match lang {
        Language::En => "Already in library \u{2014} no new books added.",
        Language::Ja => "すでにライブラリにあります \u{2014} 新しい本は追加されませんでした。",
    };
    for lang in [Language::En, Language::Ja] {
        let loc = Localizer::new(lang);
        let fluent_text = get(&loc, "notice-already-in-library");
        let legacy_text = expected(lang);

        assert_eq!(
            fluent_text, legacy_text,
            "lang={lang:?}: 'notice-already-in-library' mismatch.\n\
                 Fluent: {fluent_text:?}\n\
                 Legacy: {legacy_text:?}"
        );
    }
}

// ---- test 6a: switch swaps languages and keeps fallback -----------

/// Verifies that `Localizer::switch` performs a full catalog swap and that
/// the fallback ("en") is re-included automatically via the fallback
/// auto-append behavior relied on by ADR-0008's design.  Pins three behaviors:
///
/// 1. En→Ja→En round-trip returns the correct locale-specific value at
///    each step, proving the swap is complete (no stale bundle leaks).
/// 2. After `switch(Ja)`, `current_languages()` reports `["ja"]` — the
///    requested language only.  The fallback is loaded into the bundle set
///    but is intentionally NOT reflected in `current_languages()` (that is
///    how `FluentLanguageLoader` works: it stores only the caller-supplied
///    `language_ids`, not `load_language_ids`).  The fallback is
///    structurally guaranteed (fallback_language = "en" in i18n.toml +
///    load_languages auto-append) but cannot be observed as a runtime
///    resolution event while all catalogs are kept in ID lockstep by
///    `all_ftl_ids_present_in_every_locale`; a real fallback-resolution
///    test belongs to the PR where a translation can actually be missing.
/// 3. After `switch(Ja)`, a parameterized message contains no FSI/PDI
///    isolation marks, proving `set_use_isolating(false)` survives a swap.
#[test]
fn switch_swaps_languages_and_keeps_fallback() {
    use unic_langid::langid;

    const FSI: char = '\u{2068}';
    const PDI: char = '\u{2069}';

    // Step 1: En → Ja → En round-trip.
    let loc = Localizer::new(Language::En);
    assert_eq!(
        get(&loc, "settings-spread-single"),
        "Single",
        "En: expected 'Single'"
    );

    loc.switch(Language::Ja);
    assert_eq!(
        get(&loc, "settings-spread-single"),
        "単ページ",
        "After switch(Ja): expected '単ページ'"
    );

    // Step 2: current_languages() reflects only the requested language; the auto-appended
    // fallback ("en") is not included (FluentLanguageLoader stores the caller-supplied list).
    let current = loc.loader.current_languages();
    assert_eq!(
        current,
        vec![langid!("ja")],
        "After switch(Ja): current_languages() should be [ja], got {:?}",
        current
    );

    loc.switch(Language::En);
    assert_eq!(
        get(&loc, "settings-spread-single"),
        "Single",
        "After switch(En): expected 'Single'"
    );

    // Step 3: isolation marks off across a switch.
    loc.switch(Language::Ja);
    let mut args = HashMap::new();
    args.insert("label", "キャッシュサイズ（ページ数）".to_string());
    let result = get_args(&loc, "stepper-decrease", args);
    assert!(
        !result.contains(FSI),
        "After switch(Ja): FSI mark found in stepper-decrease: {result:?}"
    );
    assert!(
        !result.contains(PDI),
        "After switch(Ja): PDI mark found in stepper-decrease: {result:?}"
    );
}

// ---- test 6e: composed stepper labels reproduce push_strings_to_ui()'s two-step -------

/// Reproduces `push_strings_to_ui()`'s exact two-step Stepper a11y composition end-to-end
/// so that a label cross-wire or a word-order regression fails loudly.
///
/// Why this test exists:
///
/// (a) `push_strings_to_ui()` resolves `settings-cache-a11y` / `settings-preload-a11y`
///     from the live catalog, then passes that string as the `label` named arg
///     into `stepper-decrease` / `stepper-increase`.  A cross-wire — e.g.
///     feeding `settings-cache-label` ("Cache size (pages)") instead of
///     `settings-cache-a11y` ("Cache size in pages") — would produce a
///     silently wrong composed string that the existing
///     `parameterized_messages_embed_arguments` test (which hardcodes the
///     label literal and only asserts starts_with/ends_with) would never catch.
///
/// (b) The four English byte-exact literals below double as a compile-time pin
///     for the composed English defaults in `ui/Strings.slint` (lines ~91-94).
///     If `settings-cache-a11y` or `stepper-decrease` is edited in en.ftl
///     without updating the Slint defaults, this test will fail, alerting
///     the author to keep both in sync.
///
/// Japanese byte-exact equality (not ends_with) is essential: verb-final word
/// order is the entire reason composition lives in Rust rather than Slint.
/// An `ends_with` check would mask a regression like
/// `減らす（{ $label }）` (reversed order).
#[test]
fn composed_stepper_labels_match_apply_composition() {
    // ---- English -------------------------------------------------------
    let en = Localizer::new(Language::En);

    // Step 1: resolve the label from the catalog (mirrors push_strings_to_ui()'s first fl!).
    let en_cache = get(&en, "settings-cache-a11y");
    let en_preload = get(&en, "settings-preload-a11y");

    // Step 2: compose via named arg (mirrors push_strings_to_ui()'s second fl!).
    let mut args = HashMap::new();
    args.insert("label", en_cache.clone());
    assert_eq!(
        get_args(&en, "stepper-decrease", args),
        "Decrease Cache size in pages",
        "En stepper-decrease(cache): composed string mismatch — \
             check settings-cache-a11y and stepper-decrease in en.ftl \
             and the Strings.slint stepper-decrease-cache default"
    );

    let mut args = HashMap::new();
    args.insert("label", en_cache.clone());
    assert_eq!(
        get_args(&en, "stepper-increase", args),
        "Increase Cache size in pages",
        "En stepper-increase(cache): composed string mismatch — \
             check settings-cache-a11y and stepper-increase in en.ftl \
             and the Strings.slint stepper-increase-cache default"
    );

    let mut args = HashMap::new();
    args.insert("label", en_preload.clone());
    assert_eq!(
        get_args(&en, "stepper-decrease", args),
        "Decrease Preload radius",
        "En stepper-decrease(preload): composed string mismatch — \
             check settings-preload-a11y and stepper-decrease in en.ftl \
             and the Strings.slint stepper-decrease-preload default"
    );

    let mut args = HashMap::new();
    args.insert("label", en_preload.clone());
    assert_eq!(
        get_args(&en, "stepper-increase", args),
        "Increase Preload radius",
        "En stepper-increase(preload): composed string mismatch — \
             check settings-preload-a11y and stepper-increase in en.ftl \
             and the Strings.slint stepper-increase-preload default"
    );

    // Japanese byte-exact equality (not ends_with): verb-final word order is why composition
    // lives in Rust — a reorder like `減らす（{ $label }）` would still pass an ends_with check.
    let ja = Localizer::new(Language::Ja);

    let ja_cache = get(&ja, "settings-cache-a11y");
    let ja_preload = get(&ja, "settings-preload-a11y");

    let mut args = HashMap::new();
    args.insert("label", ja_cache.clone());
    assert_eq!(
        get_args(&ja, "stepper-decrease", args),
        "キャッシュサイズ（ページ数）を減らす",
        "Ja stepper-decrease(cache): byte-exact composition mismatch — \
             check settings-cache-a11y and stepper-decrease in ja.ftl"
    );

    let mut args = HashMap::new();
    args.insert("label", ja_cache.clone());
    assert_eq!(
        get_args(&ja, "stepper-increase", args),
        "キャッシュサイズ（ページ数）を増やす",
        "Ja stepper-increase(cache): byte-exact composition mismatch — \
             check settings-cache-a11y and stepper-increase in ja.ftl"
    );

    let mut args = HashMap::new();
    args.insert("label", ja_preload.clone());
    assert_eq!(
        get_args(&ja, "stepper-decrease", args),
        "先読みページ数を減らす",
        "Ja stepper-decrease(preload): byte-exact composition mismatch — \
             check settings-preload-a11y and stepper-decrease in ja.ftl"
    );

    let mut args = HashMap::new();
    args.insert("label", ja_preload.clone());
    assert_eq!(
        get_args(&ja, "stepper-increase", args),
        "先読みページ数を増やす",
        "Ja stepper-increase(preload): byte-exact composition mismatch — \
             check settings-preload-a11y and stepper-increase in ja.ftl"
    );
}

// ---- test 7: japanese notices render in japanese ---------------------

/// Successor to the deleted `open_book::tests::japanese_notices_render_in_japanese`.
/// Exercises `dynamic::format_notices` with a ja-switched loader.
#[test]
fn japanese_notices_render_in_japanese() {
    use crate::open_book::{NoticesContent, SkippedDetail};
    let loc = Localizer::new(Language::Ja);
    let content = NoticesContent {
        skipped: 3,
        skipped_detail: SkippedDetail::Archive,
        listing_truncated: false,
        leave_save_err: None,
        settings_save_err: None,
        library_save_err: None,
    };
    let notices = crate::i18n::dynamic::format_notices(loc.loader(), &content);
    assert_eq!(notices.len(), 1);
    assert!(
        notices[0].contains('3'),
        "expected count in notice, got {:?}",
        notices[0]
    );
    assert!(
        notices[0].contains("スキップ"),
        "expected Japanese notice, got {:?}",
        notices[0]
    );
}

// ---- test 8: english dynamic fns preserve historical strings ----------

/// Successor to `messages::tests::english_arms_preserve_the_historical_strings`.
/// Pins exact English output of `dynamic::` fns against the historical strings.
#[test]
fn english_dynamic_fns_preserve_historical_strings() {
    use crate::open_book::{NoticesContent, SkippedDetail};
    use crate::viewer_state::{StatusContent, StatusKind};
    use gashuu_core::{ReadingDirection, SpreadMode};

    let loc = Localizer::new(Language::En);
    let l = loc.loader();

    // Static status strings
    let no_folder = crate::i18n::dynamic::format_status(
        l,
        &StatusContent {
            pages: String::new(),
            spread: SpreadMode::Single,
            direction: ReadingDirection::Ltr,
            kind: StatusKind::NoFolder,
        },
    );
    assert_eq!(no_folder, "No folder opened");

    let no_images = crate::i18n::dynamic::format_status(
        l,
        &StatusContent {
            pages: String::new(),
            spread: SpreadMode::Single,
            direction: ReadingDirection::Ltr,
            kind: StatusKind::NoImages,
        },
    );
    assert_eq!(no_images, "Folder contains no images");

    // Notice fn pins
    let n3_archive = NoticesContent {
        skipped: 3,
        skipped_detail: SkippedDetail::Archive,
        listing_truncated: false,
        leave_save_err: None,
        settings_save_err: None,
        library_save_err: None,
    };
    let notices = crate::i18n::dynamic::format_notices(l, &n3_archive);
    assert_eq!(notices, vec!["3 entries skipped (zip-slip or oversized)"]);

    assert_eq!(crate::i18n::dynamic::added_books(l, 2), "Added 2 book(s)");
    assert_eq!(
        crate::i18n::dynamic::page_decode_error(l, 0),
        "Could not display page 1."
    );

    let n_settings_err = NoticesContent {
        skipped: 0,
        skipped_detail: SkippedDetail::None,
        listing_truncated: false,
        leave_save_err: None,
        settings_save_err: Some("x".to_string()),
        library_save_err: None,
    };
    let notices = crate::i18n::dynamic::format_notices(l, &n_settings_err);
    assert_eq!(notices, vec!["Failed to save settings: x"]);

    let n_lib_err = NoticesContent {
        skipped: 0,
        skipped_detail: SkippedDetail::None,
        listing_truncated: false,
        leave_save_err: None,
        settings_save_err: None,
        library_save_err: Some("x".to_string()),
    };
    let notices = crate::i18n::dynamic::format_notices(l, &n_lib_err);
    assert_eq!(notices, vec!["Failed to save library: x"]);

    // Pages branch: verify composed shape for a known spread/direction
    let pages_status = crate::i18n::dynamic::format_status(
        l,
        &StatusContent {
            pages: "2\u{2013}3 / 6".to_string(),
            spread: SpreadMode::Double,
            direction: ReadingDirection::Ltr,
            kind: StatusKind::Pages,
        },
    );
    assert_eq!(pages_status, "2\u{2013}3 / 6  [double \u{00b7} LTR]");

    // Pin exact English string for could_not_save_settings
    assert_eq!(
        crate::i18n::dynamic::could_not_save_settings(l, &"x"),
        "Could not save settings: x"
    );
}

// ---- test 8b: format_notices ordering -----------------------------------

/// Successor to open_book::tests::all_three_failures_emit_in_skipped_settings_library_order.
/// Asserts that format_notices produces notices in the canonical order:
/// skipped entries FIRST, then settings-save failure, then library-save failure.
#[test]
fn format_notices_preserves_skipped_settings_library_order() {
    use crate::open_book::{NoticesContent, SkippedDetail};
    let loc = Localizer::new(Language::En);
    let l = loc.loader();
    let all_three = NoticesContent {
        skipped: 2,
        skipped_detail: SkippedDetail::Archive,
        listing_truncated: false,
        leave_save_err: None,
        settings_save_err: Some("se".to_string()),
        library_save_err: Some("le".to_string()),
    };
    let notices = crate::i18n::dynamic::format_notices(l, &all_three);
    assert_eq!(notices.len(), 3, "expected 3 notices, got {:?}", notices);
    assert!(
        notices[0].contains('2'),
        "skipped notice must be first, got {:?}",
        notices[0]
    );
    assert!(
        notices[1].contains("settings"),
        "settings notice must be second, got {:?}",
        notices[1]
    );
    assert!(
        notices[2].contains("library"),
        "library notice must be third, got {:?}",
        notices[2]
    );
}

// test 6c (duplicate-ID guard) is integrated into `all_ftl_ids_present_in_every_locale`
// above via a pre-collection assertion, not a standalone test.

// ---- test 6d: message arguments match across locales --------------

/// Asserts that for every shared Fluent message ID, the set of `$variable`
/// reference names in the pattern AST is identical between en.ftl and
/// ja.ftl.  A per-locale argument-name typo (e.g. `$lable` vs `$label`)
/// would otherwise surface only as a runtime log + malformed string in PR-3.
/// The walk includes select selectors and variant patterns.
#[test]
fn message_arguments_match_across_locales() {
    use fluent_syntax::ast::{Expression, InlineExpression, PatternElement};
    use std::collections::BTreeSet;

    let en_ast = parse_ftl(include_str!("../../i18n/en/gashuu.ftl"));
    let ja_ast = parse_ftl(include_str!("../../i18n/ja/gashuu.ftl"));

    /// Collect every `$variable` in a pattern, descending into nested placeables
    /// and select expressions.
    fn collect_vars<'a>(elements: &[PatternElement<&'a str>], vars: &mut BTreeSet<&'a str>) {
        for element in elements {
            if let PatternElement::Placeable { expression } = element {
                collect_expression_vars(expression, vars);
            }
        }
    }

    fn collect_expression_vars<'a>(expression: &Expression<&'a str>, vars: &mut BTreeSet<&'a str>) {
        match expression {
            Expression::Inline(inline) => collect_inline_vars(inline, vars),
            Expression::Select { selector, variants } => {
                collect_inline_vars(selector, vars);
                for variant in variants {
                    collect_vars(&variant.value.elements, vars);
                }
            }
        }
    }

    fn collect_inline_vars<'a>(inline: &InlineExpression<&'a str>, vars: &mut BTreeSet<&'a str>) {
        match inline {
            InlineExpression::VariableReference { id } => {
                vars.insert(id.name);
            }
            InlineExpression::Placeable { expression } => collect_expression_vars(expression, vars),
            _ => {}
        }
    }

    /// Build an ID → arg-set map for one locale's AST.
    fn arg_sets<'a>(ast: &Resource<&'a str>) -> HashMap<&'a str, BTreeSet<&'a str>> {
        ast.body
            .iter()
            .filter_map(|entry| match entry {
                Entry::Message(m) => {
                    let pattern = m.value.as_ref()?;
                    let mut vars = BTreeSet::new();
                    collect_vars(&pattern.elements, &mut vars);
                    Some((m.id.name, vars))
                }
                _ => None,
            })
            .collect()
    }

    let en_args = arg_sets(&en_ast);
    let ja_args = arg_sets(&ja_ast);

    // Compare arg sets for all IDs present in both locales.
    for (id, en_vars) in &en_args {
        if let Some(ja_vars) = ja_args.get(id) {
            assert_eq!(
                en_vars, ja_vars,
                "Message '{id}': argument sets differ between en and ja.\n\
                     En vars: {en_vars:?}\n\
                     Ja vars: {ja_vars:?}"
            );
        }
    }
}
