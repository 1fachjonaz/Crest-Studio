//! Top-level application windows: list them for the window picker and find
//! a saved window again after the program was restarted (new handle).

use crate::Result;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub title: String,
    pub class: String,
    /// File name of the program, e.g. `javaw.exe`.
    pub executable: String,
}

impl WindowInfo {
    /// Label for the picker: "Title — program.exe".
    pub fn label(&self) -> String {
        if self.executable.is_empty() {
            self.title.clone()
        } else {
            format!("{} — {}", self.title, self.executable)
        }
    }
}

/// Picks the window that best fits a saved description. The executable must
/// match (if given); then an identical title beats the same window class,
/// which beats a title that merely contains the saved one. Titles change
/// (games show the level, browsers the page), so class matters more than a
/// partial title.
pub fn best_match(
    list: &[WindowInfo],
    executable: &str,
    class: Option<&str>,
    title: Option<&str>,
) -> Option<usize> {
    let mut best: Option<(i32, usize)> = None;
    for (i, w) in list.iter().enumerate() {
        if !executable.is_empty() && !w.executable.eq_ignore_ascii_case(executable) {
            continue;
        }
        let mut score = 1;
        if let Some(c) = class {
            if w.class == c {
                score += 4;
            }
        }
        if let Some(t) = title {
            if w.title == t {
                score += 8;
            } else if !t.is_empty() && w.title.to_lowercase().contains(&t.to_lowercase()) {
                score += 2;
            }
        }
        if executable.is_empty() && score == 1 {
            continue; // nothing at all matched
        }
        if best.map_or(true, |(s, _)| score > s) {
            best = Some((score, i));
        }
    }
    best.map(|(_, i)| i)
}

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, TRUE};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::System::Threading::{
        GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::*;

    fn text(hwnd: HWND) -> String {
        let mut buf = [0u16; 512];
        let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }

    fn class(hwnd: HWND) -> String {
        let mut buf = [0u16; 256];
        let n = unsafe { GetClassNameW(hwnd, &mut buf) };
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }

    fn executable(pid: u32) -> String {
        unsafe {
            let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                return String::new();
            };
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                h,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
            .is_ok();
            let _ = CloseHandle(h);
            if !ok {
                return String::new();
            }
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            path.rsplit(['\\', '/'])
                .next()
                .unwrap_or_default()
                .to_owned()
        }
    }

    /// A window someone would want to capture: visible, not cloaked (other
    /// virtual desktop / suspended UWP), not a tool window, with a title.
    fn capturable(hwnd: HWND) -> bool {
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                return false;
            }
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if ex & WS_EX_TOOLWINDOW.0 != 0 {
                return false;
            }
            let mut cloaked = 0u32;
            if DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4)
                .is_ok()
                && cloaked != 0
            {
                return false;
            }
        }
        true
    }

    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let out = &mut *(lparam.0 as *mut Vec<HWND>);
        out.push(hwnd);
        TRUE
    }

    pub fn list_windows() -> Result<Vec<WindowInfo>> {
        let mut handles: Vec<HWND> = Vec::new();
        unsafe {
            EnumWindows(
                Some(collect),
                LPARAM(&mut handles as *mut Vec<HWND> as isize),
            )?
        };
        let own = unsafe { GetCurrentProcessId() };
        let mut out = Vec::new();
        for hwnd in handles {
            if !capturable(hwnd) {
                continue;
            }
            let title = text(hwnd);
            if title.trim().is_empty() || title == "Program Manager" {
                continue;
            }
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            if pid == own {
                continue; // Crest itself: capturing it shows an endless mirror
            }
            out.push(WindowInfo {
                hwnd: hwnd.0 as isize,
                title,
                class: class(hwnd),
                executable: executable(pid),
            });
        }
        Ok(out)
    }

    pub fn is_window(hwnd: isize) -> bool {
        unsafe { IsWindow(HWND(hwnd as *mut _)).as_bool() }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub fn list_windows() -> Result<Vec<WindowInfo>> {
        Err(crate::PlatformError::Unsupported)
    }
    pub fn is_window(_hwnd: isize) -> bool {
        false
    }
}

pub use imp::{is_window, list_windows};

/// Finds a running window matching a saved description.
pub fn find(executable: &str, class: Option<&str>, title: Option<&str>) -> Option<WindowInfo> {
    let list = list_windows().ok()?;
    best_match(&list, executable, class, title).map(|i| list[i].clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(title: &str, class: &str, exe: &str) -> WindowInfo {
        WindowInfo {
            hwnd: 1,
            title: title.into(),
            class: class.into(),
            executable: exe.into(),
        }
    }

    #[test]
    fn prefers_exact_title_then_class() {
        let list = [
            w("Minecraft 1.21 - Singleplayer", "GLFW30", "javaw.exe"),
            w("Minecraft Launcher", "Chrome_WidgetWin_1", "javaw.exe"),
            w("Notepad", "Notepad", "notepad.exe"),
        ];
        // Title changed since saving, class still matches → the game window.
        assert_eq!(
            best_match(&list, "javaw.exe", Some("GLFW30"), Some("Minecraft 1.21")),
            Some(0)
        );
        // Exact title wins.
        assert_eq!(
            best_match(&list, "JAVAW.EXE", Some("x"), Some("Minecraft Launcher")),
            Some(1)
        );
        // Wrong program → nothing.
        assert_eq!(best_match(&list, "obs64.exe", None, None), None);
        // No executable saved: needs at least some match.
        assert_eq!(best_match(&list, "", None, Some("notepad")), Some(2));
        assert_eq!(best_match(&list, "", None, None), None);
    }

    #[test]
    fn labels() {
        assert_eq!(w("Game", "C", "game.exe").label(), "Game — game.exe");
        assert_eq!(w("Game", "C", "").label(), "Game");
    }
}
