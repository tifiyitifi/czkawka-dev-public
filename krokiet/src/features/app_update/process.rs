use std::path::Path;
use std::time::{Duration, Instant};

fn normalize_path(path: &Path) -> String {
    let mut text = path.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
    while text.ends_with('\\') && text.len() > 3 {
        text.pop();
    }
    text
}

pub(crate) fn path_is_under(path: &Path, directory: &Path) -> bool {
    let path = normalize_path(path);
    let directory = normalize_path(directory);
    path == directory || path.starts_with(&format!("{directory}\\"))
}

#[cfg(windows)]
mod platform {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::{Path, PathBuf};

    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};

    use super::path_is_under;

    fn process_image(pid: u32) -> Option<PathBuf> {
        // SAFETY: OpenProcess is called with the documented query-access flag and the handle is
        // closed immediately after reading the image path; null means the process is gone.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            return None;
        }
        let mut buffer = vec![0_u16; 32_768];
        let mut size = buffer.len() as u32;
        // SAFETY: buffer and size are valid for the duration of the call; the handle is open.
        let ok = unsafe { QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, buffer.as_mut_ptr(), &mut size) };
        // SAFETY: handle was returned by OpenProcess and is closed exactly once.
        unsafe { CloseHandle(handle) };
        if ok == 0 || size == 0 {
            return None;
        }
        Some(PathBuf::from(OsString::from_wide(&buffer[..size as usize])))
    }

    pub(crate) fn process_alive(pid: u32) -> bool {
        process_image(pid).is_some()
    }

    pub(crate) fn running_processes_under(directory: &Path) -> Vec<(u32, PathBuf)> {
        let mut result = Vec::new();
        // SAFETY: CreateToolhelp32Snapshot with TH32CS_SNAPPROCESS returns a snapshot handle or
        // INVALID_HANDLE_VALUE; the handle is closed before returning.
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
            return result;
        }
        // SAFETY: PROCESSENTRY32W is a plain C struct; zeroing it is a valid initial state and
        // dwSize is set to the structure size as required by Process32FirstW.
        let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        // SAFETY: entry is initialized with its declared size and remains valid for enumeration.
        let mut ok = unsafe { Process32FirstW(snapshot, &mut entry) };
        while ok != 0 {
            let pid = entry.th32ProcessID;
            if pid != 0
                && pid != std::process::id()
                && let Some(image) = process_image(pid)
                && path_is_under(&image, directory)
            {
                result.push((pid, image));
            }
            // SAFETY: entry remains valid and is overwritten in place by the next iteration.
            ok = unsafe { Process32NextW(snapshot, &mut entry) };
        }
        // SAFETY: snapshot was returned by CreateToolhelp32Snapshot and has not been closed.
        unsafe { CloseHandle(snapshot) };
        result
    }
}

#[cfg(not(windows))]
mod platform {
    use std::path::{Path, PathBuf};

    pub(crate) fn process_alive(_pid: u32) -> bool {
        false
    }

    pub(crate) fn running_processes_under(_directory: &Path) -> Vec<(u32, PathBuf)> {
        Vec::new()
    }
}

pub(crate) fn other_instances_running(install_dir: &Path, current_pid: u32) -> bool {
    platform::running_processes_under(install_dir).into_iter().any(|(pid, _)| pid != current_pid)
}

pub(crate) fn wait_until_released(install_dir: &Path, parent_pid: u32, timeout: Duration) -> bool {
    let started = Instant::now();
    loop {
        let app_running = !platform::running_processes_under(install_dir).is_empty();
        let parent_running = parent_pid != 0 && platform::process_alive(parent_pid);
        if !app_running && !parent_running {
            return true;
        }
        if started.elapsed() >= timeout {
            return false;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[cfg(windows)]
pub(crate) fn available_space(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;

    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let target = path.ancestors().find(|candidate| candidate.exists())?;
    let mut wide: Vec<u16> = target.as_os_str().encode_wide().collect();
    wide.push(0);
    let mut available = 0_u64;
    // SAFETY: wide is NUL-terminated and available points to a valid u64 for the call.
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut available, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(available)
}

#[cfg(not(windows))]
pub(crate) fn available_space(_path: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::path_is_under;

    #[test]
    fn path_containment_is_boundary_aware() {
        assert!(path_is_under(Path::new("C:/work/Czkawka/czkawka.exe"), Path::new("C:/work/Czkawka")));
        assert!(path_is_under(Path::new("C:/work/Czkawka/sub/file"), Path::new("C:/work/Czkawka")));
        assert!(!path_is_under(Path::new("C:/work/Czkawka-other/file"), Path::new("C:/work/Czkawka")));
    }
}
