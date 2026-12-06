use super::entry_policy::{classify_entry, has_image_ext, is_page_candidate, EntryClass};
use super::PageEntry;
use crate::error::CoreError;
use crate::ordering::natural_path_cmp;
use std::path::Path;

/// Collects one source's entries at open time.
pub(crate) struct ListingBuilder<M> {
    pages: Vec<(M, String)>,
    skipped: usize,
}

impl<M> ListingBuilder<M> {
    pub(crate) fn new() -> Self {
        Self {
            pages: Vec::new(),
            skipped: 0,
        }
    }

    /// Classify `name` and use `display` as the page name. Read the size only
    /// for image candidates, counting unreadable metadata as a skip.
    pub(crate) fn push(
        &mut self,
        name: &Path,
        display: String,
        is_dir: bool,
        max: u64,
        size: impl FnOnce() -> Option<u64>,
        meta: M,
    ) {
        if !is_page_candidate(name, is_dir) {
            return;
        }
        let Some(size) = size() else {
            self.push_unreadable();
            return;
        };
        match classify_entry(name, is_dir, size, max) {
            EntryClass::Page => self.pages.push((meta, display)),
            EntryClass::Skip => self.skipped += 1,
            EntryClass::Ignore => {}
        }
    }

    /// Count a name rejected by the source's containment check only if it
    /// has an image extension.
    pub(crate) fn push_unsafe_name(&mut self, raw: &Path) {
        if has_image_ext(raw) {
            self.skipped += 1;
        }
    }

    /// Count an unreadable entry or walk error.
    pub(crate) fn push_unreadable(&mut self) {
        self.skipped += 1;
    }

    /// Index an entry without the membership rule for ZIP size-boundary tests.
    #[cfg(test)]
    pub(crate) fn push_any(&mut self, display: String, meta: M) {
        self.pages.push((meta, display));
    }

    /// Sort by display name using natural path order and freeze the list.
    pub(crate) fn finish(mut self) -> PageListing<M> {
        self.pages.sort_by(|a, b| natural_path_cmp(&a.1, &b.1));
        PageListing {
            pages: self.pages,
            skipped: self.skipped,
        }
    }
}

/// A source's frozen, ordered page list.
pub(crate) struct PageListing<M> {
    pages: Vec<(M, String)>,
    skipped: usize,
}

impl<M> PageListing<M> {
    pub(crate) fn len(&self) -> usize {
        self.pages.len()
    }

    /// Return metadata and the display name of page `index`.
    pub(crate) fn get(&self, index: usize) -> Result<(&M, &str), CoreError> {
        self.pages
            .get(index)
            .map(|(meta, name)| (meta, name.as_str()))
            .ok_or(CoreError::IndexOutOfRange {
                index,
                len: self.len(),
            })
    }

    pub(crate) fn page_entries(&self) -> Vec<PageEntry> {
        self.pages
            .iter()
            .map(|(_, name)| PageEntry { name: name.clone() })
            .collect()
    }

    pub(crate) fn skipped(&self) -> usize {
        self.skipped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_classifies_pages_skips_and_noise() {
        let mut builder = ListingBuilder::new();
        for (name, is_dir, size) in [
            ("b.png", false, 3),
            ("a.png", false, 10),
            ("notes.txt", false, 10),
            ("__MACOSX/._a.png", false, 10),
            ("dir", true, 10),
        ] {
            builder.push(Path::new(name), name.into(), is_dir, 5, || Some(size), ());
        }
        let listing = builder.finish();
        assert_eq!(listing.len(), 1);
        assert_eq!(listing.skipped(), 1);
    }

    #[test]
    fn unreadable_size_counts_as_a_skip() {
        let mut builder = ListingBuilder::new();
        builder.push(Path::new("a.png"), "a.png".into(), false, 5, || None, ());
        assert_eq!(builder.finish().skipped(), 1);
    }

    #[test]
    fn size_is_not_read_for_noise() {
        let mut builder = ListingBuilder::new();
        builder.push(
            Path::new("notes.txt"),
            "notes.txt".into(),
            false,
            5,
            || panic!("size read"),
            (),
        );
        assert_eq!(builder.finish().len(), 0);
    }

    #[test]
    fn unsafe_names_count_only_images() {
        let mut builder = ListingBuilder::<()>::new();
        builder.push_unsafe_name(Path::new("../x.png"));
        builder.push_unsafe_name(Path::new("../x.txt"));
        assert_eq!(builder.finish().skipped(), 1);
    }

    #[test]
    fn finish_sorts_folder_by_folder() {
        let mut builder = ListingBuilder::new();
        for (meta, name) in ["1/c.png", "01/b.png", "1/a.png"].into_iter().enumerate() {
            builder.push(Path::new(name), name.into(), false, 5, || Some(3), meta);
        }
        let listing = builder.finish();
        let names: Vec<_> = listing
            .page_entries()
            .into_iter()
            .map(|entry| entry.name)
            .collect();
        assert_eq!(names, ["01/b.png", "1/a.png", "1/c.png"]);
        assert_eq!(listing.get(0).unwrap(), (&1, "01/b.png"));
    }

    #[test]
    fn get_out_of_range_reports_the_length() {
        let mut builder = ListingBuilder::new();
        for name in ["a.png", "b.png"] {
            builder.push(Path::new(name), name.into(), false, 5, || Some(3), ());
        }
        assert!(matches!(
            builder.finish().get(2),
            Err(CoreError::IndexOutOfRange { index: 2, len: 2 })
        ));
    }
}
