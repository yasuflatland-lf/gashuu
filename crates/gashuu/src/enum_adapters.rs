//! Enum <-> ComboBox index conversions for the settings dialog.
//!
//! `*_to_index` use exhaustive matches so a new enum variant becomes a compile
//! error; `index_to_*` default to the first variant for any out-of-range index
//! Slint may send (the index is a raw i32). The ordering is authoritative and
//! MUST match the ComboBox model order in the `ui/settings/*.slint` files; the
//! `combo_models_match_rust_index_order_*` tests read those models and guard it:
//!   ReadingDirection: Ltr=0, Rtl=1
//!   SpreadMode:       Single=0, Double=1, Auto=2
//!   CoverMode:        Standalone=0, Paired=1
//!   FitMode:          Whole=0, Width=1, Actual=2
//!   Language:         En=0, Ja=1

use gashuu_core::{CoverMode, FitMode, Language, ReadingDirection, SpreadMode};

pub(crate) fn reading_direction_to_index(d: ReadingDirection) -> i32 {
    match d {
        ReadingDirection::Ltr => 0,
        ReadingDirection::Rtl => 1,
    }
}

pub(crate) fn index_to_reading_direction(i: i32) -> ReadingDirection {
    match i {
        1 => ReadingDirection::Rtl,
        _ => ReadingDirection::Ltr,
    }
}

pub(crate) fn spread_mode_to_index(m: SpreadMode) -> i32 {
    match m {
        SpreadMode::Single => 0,
        SpreadMode::Double => 1,
        SpreadMode::Auto => 2,
    }
}

pub(crate) fn index_to_spread_mode(i: i32) -> SpreadMode {
    match i {
        1 => SpreadMode::Double,
        2 => SpreadMode::Auto,
        _ => SpreadMode::Single,
    }
}

pub(crate) fn cover_mode_to_index(m: CoverMode) -> i32 {
    match m {
        CoverMode::Standalone => 0,
        CoverMode::Paired => 1,
    }
}

pub(crate) fn index_to_cover_mode(i: i32) -> CoverMode {
    match i {
        1 => CoverMode::Paired,
        _ => CoverMode::Standalone,
    }
}

pub(crate) fn fit_mode_to_index(m: FitMode) -> i32 {
    match m {
        FitMode::Whole => 0,
        FitMode::Width => 1,
        FitMode::Actual => 2,
    }
}

pub(crate) fn index_to_fit_mode(i: i32) -> FitMode {
    match i {
        1 => FitMode::Width,
        2 => FitMode::Actual,
        _ => FitMode::Whole,
    }
}

pub(crate) fn language_to_index(l: Language) -> i32 {
    match l {
        Language::En => 0,
        Language::Ja => 1,
    }
}

pub(crate) fn index_to_language(i: i32) -> Language {
    match i {
        1 => Language::Ja,
        _ => Language::En,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const READING_SETTINGS: &str = include_str!("../ui/settings/ReadingSettings.slint");
    const DISPLAY_SETTINGS: &str = include_str!("../ui/settings/DisplaySettings.slint");
    const GENERAL_SETTINGS: &str = include_str!("../ui/settings/GeneralSettings.slint");

    fn combo_models(src: &str) -> Vec<Vec<String>> {
        src.lines()
            .filter_map(|line| line.split_once("model: ["))
            .map(|(_, model)| {
                let (items, _) = model
                    .split_once(']')
                    .expect("settings combo model must close on the same line");
                items
                    .split(',')
                    .map(|item| item.trim().to_owned())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn combo_models_parser_finds_every_settings_combo() {
        assert_eq!(combo_models(READING_SETTINGS).len(), 2);
        assert_eq!(combo_models(DISPLAY_SETTINGS).len(), 2);
        assert_eq!(combo_models(GENERAL_SETTINGS).len(), 1);
    }

    #[test]
    fn combo_models_match_rust_index_order_for_reading_direction() {
        let models = combo_models(READING_SETTINGS);
        let model = &models[0];
        let expected = [
            (ReadingDirection::Ltr, "Strings.settings-direction-ltr"),
            (ReadingDirection::Rtl, "Strings.settings-direction-rtl"),
        ];

        assert_eq!(model.len(), expected.len());
        for (direction, label) in expected {
            assert_eq!(model[reading_direction_to_index(direction) as usize], label);
        }
    }

    #[test]
    fn combo_models_match_rust_index_order_for_spread_mode() {
        let models = combo_models(READING_SETTINGS);
        let model = &models[1];
        let expected = [
            (SpreadMode::Single, "Strings.settings-spread-single"),
            (SpreadMode::Double, "Strings.settings-spread-double"),
            (SpreadMode::Auto, "Strings.settings-spread-auto"),
        ];

        assert_eq!(model.len(), expected.len());
        for (mode, label) in expected {
            assert_eq!(model[spread_mode_to_index(mode) as usize], label);
        }
    }

    #[test]
    fn combo_models_match_rust_index_order_for_cover_mode() {
        let models = combo_models(DISPLAY_SETTINGS);
        let model = &models[0];
        let expected = [
            (CoverMode::Standalone, "Strings.settings-cover-standalone"),
            (CoverMode::Paired, "Strings.settings-cover-paired"),
        ];

        assert_eq!(model.len(), expected.len());
        for (mode, label) in expected {
            assert_eq!(model[cover_mode_to_index(mode) as usize], label);
        }
    }

    #[test]
    fn combo_models_match_rust_index_order_for_fit_mode() {
        let models = combo_models(DISPLAY_SETTINGS);
        let model = &models[1];
        let expected = [
            (FitMode::Whole, "Strings.settings-fit-whole"),
            (FitMode::Width, "Strings.settings-fit-width"),
            (FitMode::Actual, "Strings.settings-fit-actual"),
        ];

        assert_eq!(model.len(), expected.len());
        for (mode, label) in expected {
            assert_eq!(model[fit_mode_to_index(mode) as usize], label);
        }
    }

    #[test]
    fn combo_models_match_rust_index_order_for_language() {
        let models = combo_models(GENERAL_SETTINGS);
        let model = &models[0];
        let expected = [
            (Language::En, r#""English""#),
            (Language::Ja, r#""日本語""#),
        ];

        assert_eq!(model.len(), expected.len());
        for (language, label) in expected {
            assert_eq!(model[language_to_index(language) as usize], label);
        }
    }

    #[test]
    fn out_of_range_indices_clamp_to_first_variant() {
        for bad in [-1, 3, 99, i32::MIN, i32::MAX] {
            assert_eq!(index_to_reading_direction(bad), ReadingDirection::Ltr);
            assert_eq!(index_to_spread_mode(bad), SpreadMode::Single);
            assert_eq!(index_to_cover_mode(bad), CoverMode::Standalone);
            assert_eq!(index_to_fit_mode(bad), FitMode::Whole);
            assert_eq!(index_to_language(bad), Language::En);
        }
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        fn check_indices<T: Copy + std::fmt::Debug + PartialEq>(
            variants: &[T],
            encode: fn(T) -> i32,
            decode: fn(i32) -> T,
            index: i32,
        ) -> Result<(), TestCaseError> {
            for (position, &variant) in variants.iter().enumerate() {
                prop_assert_eq!(encode(variant), position as i32);
                prop_assert_eq!(decode(position as i32), variant);
            }
            let expected = usize::try_from(index)
                .ok()
                .and_then(|i| variants.get(i))
                .unwrap_or(&variants[0]);
            prop_assert_eq!(decode(index), *expected);
            Ok(())
        }

        proptest! {
            /// Combo indices identify distinct variants in order and unknown indices select the first.
            #[test]
            fn prop_index_decodes_to_the_variant_at_that_index_else_the_first(i in any::<i32>()) {
                check_indices(&[ReadingDirection::Ltr, ReadingDirection::Rtl], reading_direction_to_index, index_to_reading_direction, i)?;
                check_indices(&[SpreadMode::Single, SpreadMode::Double, SpreadMode::Auto], spread_mode_to_index, index_to_spread_mode, i)?;
                check_indices(&[CoverMode::Standalone, CoverMode::Paired], cover_mode_to_index, index_to_cover_mode, i)?;
                check_indices(&[FitMode::Whole, FitMode::Width, FitMode::Actual], fit_mode_to_index, index_to_fit_mode, i)?;
                check_indices(&[Language::En, Language::Ja], language_to_index, index_to_language, i)?;
            }
        }
    }
}
