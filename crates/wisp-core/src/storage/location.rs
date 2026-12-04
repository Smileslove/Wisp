//! Default platform-local data-directory resolution for Wisp.

use crate::error::{Error, Result};
use std::path::PathBuf;

#[cfg(target_os = "linux")]
const DATA_DIRECTORY_NAME: &str = "wisp";
#[cfg(not(target_os = "linux"))]
const DATA_DIRECTORY_NAME: &str = "Wisp";

pub(super) fn default_path() -> Result<PathBuf> {
    default_path_from(dirs::data_local_dir())
}

fn default_path_from(data_local_dir: Option<PathBuf>) -> Result<PathBuf> {
    data_local_dir
        .map(|directory| directory.join(DATA_DIRECTORY_NAME))
        .ok_or_else(|| {
            Error::Other("cannot determine the platform-local data directory for Wisp".to_string())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_path_uses_platform_local_data_directory() -> Result<()> {
        let local = PathBuf::from("/example/local-data");
        assert_eq!(
            default_path_from(Some(local.clone()))?,
            local.join(DATA_DIRECTORY_NAME)
        );
        assert!(default_path_from(None).is_err());

        let resolved = default_path()?;
        assert_eq!(resolved.file_name(), Some(DATA_DIRECTORY_NAME.as_ref()));
        assert!(resolved.is_absolute());
        Ok(())
    }
}
