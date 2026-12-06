//! Desktop directories for persisted documents and cached thumbnails.

use crate::CoreError;
use directories::ProjectDirs;
use std::path::{Path, PathBuf};

fn resolve_dir(error: CoreError, dir: fn(&ProjectDirs) -> &Path) -> Result<PathBuf, CoreError> {
    let dirs = ProjectDirs::from("", "", "gashuu").ok_or(error)?;
    Ok(dir(&dirs).to_path_buf())
}

pub(crate) fn config_dir() -> Result<PathBuf, CoreError> {
    resolve_dir(CoreError::NoConfigDir, ProjectDirs::config_dir)
}

pub(crate) fn data_dir() -> Result<PathBuf, CoreError> {
    resolve_dir(CoreError::NoDataDir, ProjectDirs::data_dir)
}

pub(crate) fn cache_dir() -> Result<PathBuf, CoreError> {
    resolve_dir(CoreError::NoCacheDir, ProjectDirs::cache_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LIBRARY_KEY, SETTINGS_KEY};

    #[test]
    fn document_and_cache_dirs_resolve_under_the_project() -> Result<(), CoreError> {
        assert!(config_dir()?
            .join(SETTINGS_KEY)
            .ends_with("gashuu/settings.json"));
        assert!(data_dir()?
            .join(LIBRARY_KEY)
            .ends_with("gashuu/library.json"));
        assert!(crate::FsThumbStore::new().is_ok());
        Ok(())
    }
}
