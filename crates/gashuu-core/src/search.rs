//! Search predicates over the library domain.
//!
//! These are pure, headless domain rules ("does this `Book` match a query?")
//! shared by the presentation layer's visible-row projection. The projection
//! itself (mapping a match onto carousel row indices) stays in the UI crate;
//! only the predicate lives here, next to the other `Book`/`Library`
//! derivations (`display_title`, `ReadingProgress`).

use crate::Book;

/// Lowercase each character independently and unify the two lowercase Greek sigmas.
fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|ch| if ch == 'ς' { 'σ' } else { ch })
        .collect()
}

/// Match a query against the display title only, using a caseless substring search.
/// An empty query matches every book. The query is not trimmed, so leading and
/// trailing whitespace is significant.
///
/// Per-character folding leaves `ß` distinct from `SS`. Turkish dotted and
/// dotless I follow Unicode default lowercase rules.
pub fn book_matches(book: &Book, query: &str) -> bool {
    query.is_empty() || fold(book.title()).contains(&fold(query))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BookId;
    use crate::Library;

    #[test]
    fn fc16_query_sigma_matches_final_sigma_in_title() {
        let book = Book::new(BookId::new("1"), "ΟΔΟΣ".into());
        for query in ["ΟΣ", "Σ", "σ", "ς"] {
            assert!(book_matches(&book, query), "query {query:?}");
        }
    }

    #[test]
    fn t03_lone_sigma_matches_title_ending_in_sigma() {
        let book = Book::new(BookId::new("1"), "ςΣ".into());
        assert!(book_matches(&book, "Σ"));
    }

    #[test]
    fn t03_query_case_does_not_change_the_result() {
        let book = Book::new(BookId::new("1"), "Σς".into());
        assert!(book_matches(&book, "ςς"));
        assert!(book_matches(&book, "ΣΣ"));
    }

    #[test]
    fn incremental_greek_prefix_matches() {
        let book = Book::new(BookId::new("1"), "ΑΣΤΕΡΙΞ".into());
        assert!(book_matches(&book, "ΑΣ"));
    }

    #[test]
    fn id_is_not_searched_on_desktop() {
        let book = Book::new(BookId::new("/manga/Akira/Vol 01.cbz"), "Vol 01".into());
        assert!(book_matches(&book, "vol 01"));
        assert!(book_matches(&book, "VOL 01"));
        for query in ["akira", "/MANGA/AKIRA", "cbz"] {
            assert!(!book_matches(&book, query), "query {query:?}");
        }
    }

    #[test]
    fn id_is_not_searched_in_the_browser() {
        let id = BookId::new("books/123e4567-e89b-42d3-a456-426614174000/x.cbz");
        let book = Book::new(id, "x".into());
        assert!(book_matches(&book, "X"));
        for query in ["books", "/", "123e"] {
            assert!(!book_matches(&book, query), "query {query:?}");
        }
    }

    #[test]
    fn book_matches_empty_query_matches_everything() {
        let mut lib = Library::new();
        assert!(lib
            .add(BookId::new("/manga/One Piece.cbz"), "One Piece".into())
            .is_some());
        assert!(book_matches(&lib.books()[0], ""));
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        fn search_text() -> impl Strategy<Value = String> {
            let alphabet = vec![
                'a', 'A', 'z', 'Z', 'σ', 'ς', 'Σ', 'ο', 'Ο', 'δ', 'Δ', 'é', 'É', '本', ' ',
            ];
            prop::collection::vec(prop::sample::select(alphabet), 0..=12)
                .prop_map(|chars| chars.into_iter().collect())
        }

        proptest! {
            #[test]
            fn prop_title_substring_matches(title in search_text()) {
                let book = Book::new(BookId::new("1"), title.clone());
                let chars: Vec<_> = title.chars().collect();
                for start in 0..=chars.len() {
                    for end in start..=chars.len() {
                        let query: String = chars[start..end].iter().collect();
                        prop_assert!(book_matches(&book, &query), "title {title:?}, query {query:?}");
                    }
                }
            }

            #[test]
            fn prop_query_case_does_not_matter(title in search_text(), query in search_text()) {
                let book = Book::new(BookId::new("1"), title);
                let matches = book_matches(&book, &query);
                prop_assert_eq!(matches, book_matches(&book, &query.to_uppercase()));
                prop_assert_eq!(matches, book_matches(&book, &query.to_lowercase()));
            }

            #[test]
            fn prop_id_never_matters(title in search_text(), query in search_text()) {
                let first = Book::new(BookId::new("1"), title.clone());
                let second = Book::new(BookId::new(format!("2/{query}")), title);
                prop_assert_eq!(book_matches(&first, &query), book_matches(&second, &query));
            }
        }
    }
}
