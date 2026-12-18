//! Bring a character's EVE client window to the front (Windows only).

/// The EVE client's window title for a logged-in character is "EVE - Name".
fn is_client_title(title: &str, character_name: &str) -> bool {
    title
        .strip_prefix("EVE - ")
        .is_some_and(|n| n.trim().eq_ignore_ascii_case(character_name.trim()))
}

/// Restore and focus the client logged in as `character_name`.
/// Returns false when no such window is open.
#[cfg(windows)]
pub fn bring_to_front(character_name: &str) -> bool {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, IsIconic, IsWindowVisible, SetForegroundWindow, ShowWindow,
        SW_RESTORE,
    };

    struct Search<'a> {
        name: &'a str,
        found: HWND,
    }

    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> i32 {
        // SAFETY: lparam is the &mut Search passed to EnumWindows below, alive for the call.
        let search = unsafe { &mut *(lparam as *mut Search) };
        let mut buf = [0u16; 256];
        // SAFETY: buf is a valid writable buffer of the given length.
        let len = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if len > 0 && unsafe { IsWindowVisible(hwnd) } != 0 {
            let title = String::from_utf16_lossy(&buf[..len as usize]);
            if is_client_title(&title, search.name) {
                search.found = hwnd;
                return 0; // stop
            }
        }
        1
    }

    let mut search = Search {
        name: character_name,
        found: std::ptr::null_mut(),
    };
    // SAFETY: the callback only uses `search` during this call.
    unsafe { EnumWindows(Some(visit), &mut search as *mut Search as LPARAM) };
    if search.found.is_null() {
        return false;
    }
    // SAFETY: found is a window handle EnumWindows just gave us.
    unsafe {
        if IsIconic(search.found) != 0 {
            ShowWindow(search.found, SW_RESTORE);
        }
        SetForegroundWindow(search.found) != 0
    }
}

#[cfg(not(windows))]
pub fn bring_to_front(_character_name: &str) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_only_that_characters_client() {
        assert!(is_client_title("EVE - WildGear", "WildGear"));
        assert!(is_client_title("EVE - ham Norris", "Ham Norris"));
        assert!(!is_client_title("EVE - Hamilton Norris", "ham Norris"));
        assert!(!is_client_title("EVE", "WildGear"));
        assert!(!is_client_title("Market Toolbox", "WildGear"));
    }
}
