use super::*;
use windows_sys::Win32::System::Threading::*;

fn matches(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p.ends_with(r"\codex.exe")
        || (p.ends_with(r"\chatgpt.exe")
            && (p.contains(r"\openai.codex_") || p.contains(r"\codex\app\")))
}

unsafe fn candidate(h: HWND) -> bool {
    if IsWindowVisible(h) == 0
        || !GetWindow(h, GW_OWNER).is_null()
        || GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
    {
        return false;
    }
    let mut class = [0u16; 64];
    let len = GetClassNameW(h, class.as_mut_ptr(), 64);
    if !String::from_utf16_lossy(&class[..len as usize]).starts_with("Chrome_WidgetWin_") {
        return false;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if proc.is_null() {
        return false;
    }
    let mut path = [0u16; 1024];
    let mut n = path.len() as u32;
    let ok = QueryFullProcessImageNameW(proc, 0, path.as_mut_ptr(), &mut n);
    CloseHandle(proc);
    ok != 0 && matches(&String::from_utf16_lossy(&path[..n as usize]))
}

unsafe extern "system" fn choose(h: HWND, ctx: LPARAM) -> i32 {
    if candidate(h) {
        let result = &mut *(ctx as *mut HWND);
        if (*result).is_null() || IsIconic(h) == 0 {
            *result = h;
        }
        if IsIconic(h) == 0 {
            return 0;
        }
    }
    1
}

pub unsafe fn find() -> HWND {
    let mut result: HWND = null_mut();
    EnumWindows(Some(choose), &mut result as *mut HWND as isize);
    result
}

pub struct Host {
    target: HWND,
    last_foreground: HWND,
    poll: u32,
    standalone: bool,
    pub dy: i32,
}
impl Host {
    pub unsafe fn new(standalone: bool) -> Self {
        Self {
            target: if standalone { null_mut() } else { find() },
            last_foreground: null_mut(),
            poll: 0,
            standalone,
            dy: 0,
        }
    }
    pub fn attached(&self) -> bool {
        !self.target.is_null()
    }
    pub unsafe fn frame(&mut self, own: HWND, dragging: bool) -> Option<(RECT, RECT, u32)> {
        let fg = GetForegroundWindow();
        if !self.standalone {
            if fg != self.last_foreground && !fg.is_null() && fg != own && candidate(fg) {
                self.target = fg
            }
            self.last_foreground = fg;
            self.poll += 1;
            if self.attached() && (IsWindow(self.target) == 0 || IsWindowVisible(self.target) == 0)
            {
                self.target = null_mut();
                self.poll = 0
            }
            if self.poll >= 12 {
                self.poll = 0;
                if !self.attached() || IsIconic(self.target) != 0 {
                    self.target = find()
                }
            }
        }
        let target = self.target;
        if !self.standalone && target.is_null() {
            return None;
        }
        if self.attached() && !dragging {
            if target != fg && GetAncestor(fg, GA_ROOTOWNER) != target && fg != own && !fg.is_null()
            {
                return None;
            }
            if IsIconic(target) != 0 {
                return None;
            }
        }
        let mut mon = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let loc = if self.attached() { target } else { own };
        GetMonitorInfoW(MonitorFromWindow(loc, MONITOR_DEFAULTTONEAREST), &mut mon);
        let mut r = mon.rcWork;
        if self.attached() {
            let mut origin = POINT::default();
            if GetClientRect(target, &mut r) == 0 || ClientToScreen(target, &mut origin) == 0 {
                return None;
            }
            r.left = origin.x;
            r.top = origin.y;
            r.right += origin.x;
            r.bottom += origin.y;
        }
        let dpi = GetDpiForWindow(loc).max(96);
        Some((r, mon.rcWork, dpi))
    }
}
// Work entirely in physical client pixels, intersecting the work area so
// neither a partially off-screen host nor a mixed-DPI monitor can push us outside.
pub fn place(frame: RECT, work: RECT, dpi: u32, mode: Mode, dy: i32) -> Option<[i32; 4]> {
    let (w, h) = mode.size();
    let (w, h) = (scale(w, dpi), scale(h, dpi));
    let left = frame.left.max(work.left);
    let top = frame.top.max(work.top);
    let right = frame.right.min(work.right);
    let bottom = frame.bottom.min(work.bottom);
    if right - left < w || bottom - top < h {
        return None;
    }
    let margin = scale(12, dpi);
    let pad = margin.min((bottom - top - h) / 2);
    let x = (right - w - margin).max(left);
    let y = ((frame.top + frame.bottom - h) / 2 + dy).clamp(top + pad, bottom - h - pad);
    Some([x, y, w, h])
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn host_identity() {
        assert!(matches(
            r"C:\Program Files\WindowsApps\OpenAI.Codex_26.0\app\ChatGPT.exe"
        ));
        assert!(matches(r"C:\apps\Codex.exe"));
        assert!(!matches(r"C:\other\ChatGPT.exe"));
    }
    #[test]
    fn anchored() {
        let m = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        for dpi in [96, 120, 144, 192] {
            for dy in [-2000, 0, 2000] {
                for mode in [Mode::Dot, Mode::Bar, Mode::Panel] {
                    for frame in [
                        m,
                        RECT {
                            left: -1500,
                            top: 200,
                            right: -600,
                            bottom: 800,
                        },
                        RECT {
                            left: -1200,
                            top: -100,
                            right: 120,
                            bottom: 710,
                        },
                    ] {
                        let [x, y, w, h] = place(frame, m, dpi, mode, dy).unwrap();
                        assert!(x >= frame.left.max(m.left) && y >= frame.top.max(m.top));
                        assert_eq!(x + w, frame.right.min(m.right) - scale(12, dpi));
                        assert!(y + h <= frame.bottom.min(m.bottom));
                    }
                }
            }
        }
        let f = RECT {
            left: 190,
            top: 200,
            right: 1546,
            bottom: 893,
        };
        let m = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1032,
        };
        assert_eq!(place(f, m, 96, Mode::Dot, 0), Some([1512, 535, 22, 22]));
        assert_eq!(place(f, m, 96, Mode::Panel, 0), Some([1330, 485, 204, 122]));
        assert!(place(
            RECT {
                left: 0,
                top: 0,
                right: 90,
                bottom: 90
            },
            m,
            96,
            Mode::Panel,
            0
        )
        .is_none());
    }
}
