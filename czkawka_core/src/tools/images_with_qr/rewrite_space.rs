use std::path::{Path, PathBuf};

/// Free bytes available to the current user on the volume that holds `directory`.
pub(crate) fn available_space(directory: &Path) -> Result<u64, String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;

        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

        let wide: Vec<u16> = directory.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let mut available = 0_u64;
        // SAFETY: `wide` is NUL-terminated and lives through the call; `available` is a valid writable pointer.
        let result = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut available, std::ptr::null_mut(), std::ptr::null_mut()) };
        if result == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(available)
    }
    #[cfg(unix)]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;

        let path = CString::new(directory.as_os_str().as_bytes()).map_err(|error| error.to_string())?;
        // SAFETY: `statvfs` is a plain C struct that zero-initialises valid fields for `statvfs` to fill.
        let mut stats: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: `path` is NUL-terminated and `stats` is a valid writable pointer for the call.
        let result = unsafe { libc::statvfs(path.as_ptr(), &mut stats) };
        if result != 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok((stats.f_bavail as u64).saturating_mul(stats.f_frsize as u64))
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = directory;
        Err("free space is not supported on this platform".to_string())
    }
}

/// Plans that rewrite archives on one volume share the same free-space budget.
pub(crate) fn volume_key(directory: &Path) -> String {
    #[cfg(windows)]
    {
        let resolved = dunce::canonicalize(directory).unwrap_or_else(|_| directory.to_path_buf());
        let mut root = PathBuf::new();
        for component in resolved.components().take(2) {
            root.push(component.as_os_str());
        }
        let key = root.to_string_lossy().to_ascii_lowercase();
        if key.is_empty() { resolved.to_string_lossy().to_ascii_lowercase() } else { key }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;

        match std::fs::metadata(directory) {
            Ok(metadata) => format!("dev-{}", metadata.dev()),
            Err(_) => directory.to_string_lossy().into_owned(),
        }
    }
    #[cfg(not(any(windows, unix)))]
    {
        directory.to_string_lossy().into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::{available_space, volume_key};

    #[test]
    fn available_space_is_positive_for_an_existing_directory() {
        let temp = tempfile::tempdir().unwrap();
        let available = available_space(temp.path()).unwrap();
        assert_ne!(available, 0, "free space reported as {available}");
    }

    #[test]
    fn two_directories_on_the_same_volume_share_a_key() {
        let temp = tempfile::tempdir().unwrap();
        let nested = temp.path().join("nested");
        std::fs::create_dir(&nested).unwrap();
        assert_eq!(volume_key(temp.path()), volume_key(&nested));
    }

    #[test]
    fn a_missing_directory_fails_the_free_space_query() {
        let temp = tempfile::tempdir().unwrap();
        let missing = temp.path().join("missing");
        available_space(&missing).unwrap_err();
    }
}
