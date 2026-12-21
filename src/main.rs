#![windows_subsystem = "windows"]
mod draw;
mod host;
mod quiz;
use host::Host;
use quiz::Quiz;
use std::{
    cell::RefCell,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::ShellExecuteW, WindowsAndMessaging::*},
    },
};
const REOPEN: u32 = WM_APP + 1;
fn scale(n: i32, dpi: u32) -> i32 {
    (n * dpi as i32 + 48) / 96
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    None,
    Move,
    Fold,
    Expand,
    Close,
    Generate,
    Copy,
    Score,
    Folder,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Dot,
    Bar,
    Panel,
}
impl Mode {
    fn size(self) -> (i32, i32) {
        match self {
            Self::Dot => (22, 22),
            Self::Bar => (100, 28),
            Self::Panel => (204, 122),
        }
    }
    fn radius(self) -> i32 {
        match self {
            Self::Dot => 11,
            Self::Bar => 14,
            Self::Panel => 15,
        }
    }
    fn right_click(self) -> Self {
        if self == Self::Bar {
            Self::Dot
        } else {
            Self::Bar
        }
    }
    fn select(self, action: Action) -> Self {
        match action {
            Action::Expand => Self::Panel,
            Action::Fold => Self::Dot,
            _ => self,
        }
    }
}
struct App {
    host: Host,
    root: PathBuf,
    quiz: Option<Quiz>,
    mode: Mode,
    bounds: [i32; 4],
    dpi: u32,
    hover: Action,
    down: Action,
    start_y: i32,
    dragged: bool,
    offset: i32,
    note: Option<String>,
    error: bool,
    note_at: std::time::Instant,
}
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}

unsafe fn clipboard(h: HWND, msg: &str) -> bool {
    let wide: Vec<u16> = msg.encode_utf16().chain([0]).collect();
    let mem = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
    if mem.is_null() {
        return false;
    }
    let dest = GlobalLock(mem);
    if dest.is_null() {
        GlobalFree(mem);
        return false;
    }
    std::ptr::copy_nonoverlapping(wide.as_ptr(), dest.cast(), wide.len());
    GlobalUnlock(mem);
    for _ in 0..6 {
        if OpenClipboard(h) != 0 {
            let ok = EmptyClipboard() != 0 && !SetClipboardData(13, mem).is_null();
            CloseClipboard();
            if ok {
                return true;
            }
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(12));
    }
    GlobalFree(mem);
    false
}

unsafe fn open(h: HWND, path: &Path) -> bool {
    let name: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    (ShellExecuteW(h, w!("open"), name.as_ptr(), null(), null(), SW_SHOWNORMAL) as isize) > 32
}

impl App {
    unsafe fn layout(&mut self, h: HWND) {
        if !self.error && self.note.is_some() && self.note_at.elapsed().as_secs() >= 3 {
            self.note = None;
            if self.mode == Mode::Panel && self.bounds[2] > 0 {
                draw::paint(h, self);
            }
        }
        let Some((frame, work, dpi)) = self.host.frame(h, self.down != Action::None) else {
            if IsWindowVisible(h) != 0 {
                ShowWindow(h, SW_HIDE);
            }
            return;
        };
        let Some(pos) = host::place(frame, work, dpi, self.mode, self.host.dy) else {
            if IsWindowVisible(h) != 0 {
                ShowWindow(h, SW_HIDE);
            }
            return;
        };
        let [x, y, width, height] = pos;
        let resize = pos[2..] != self.bounds[2..] || dpi != self.dpi;
        self.dpi = dpi;
        if pos != self.bounds || IsWindowVisible(h) == 0 {
            self.bounds = pos;
            if resize {
                draw::paint(h, self);
            }
            SetWindowPos(
                h,
                HWND_TOPMOST,
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        if self.hover != Action::None {
            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            if pt.x < x || pt.x >= x + width || pt.y < y || pt.y >= y + height {
                self.hover = Action::None;
                draw::paint(h, self);
            }
        }
    }
    unsafe fn run(&mut self, h: HWND, id: Action) {
        match id {
            Action::Fold | Action::Expand => {
                self.mode = self.mode.select(id);
                self.hover = Action::None;
                self.layout(h);
            }
            Action::Close => {
                PostMessageW(h, WM_CLOSE, 0, 0);
            }
            Action::Generate | Action::Copy => {
                if id == Action::Generate {
                    match Quiz::generate(&self.root) {
                        Ok(q) => self.quiz = Some(q),
                        Err(e) => {
                            self.error = true;
                            self.note = Some("出题失败，请检查权限".into());
                            let s: Vec<_> = e.to_string().encode_utf16().chain([0]).collect();
                            MessageBoxW(h, s.as_ptr(), w!("未能生成题组"), MB_OK | MB_ICONWARNING);
                            return;
                        }
                    }
                }
                if let Some(q) = &self.quiz {
                    self.error = !clipboard(h, &q.prompt());
                    self.note = Some(if self.error {
                        "复制失败，请重试".into()
                    } else {
                        "已复制提示词".into()
                    });
                }
            }
            Action::Folder | Action::Score => {
                if let Some(q) = &self.quiz {
                    let path = if id == Action::Folder {
                        q.dir.clone()
                    } else {
                        q.dir.join("score.html")
                    };
                    self.error = !open(h, &path);
                    self.note = Some(if self.error {
                        "打开失败".into()
                    } else {
                        format!("题组  {}", q.id)
                    });
                }
            }
            _ => (),
        }
    }
    fn hit(&self, lp: LPARAM) -> Action {
        let x = lp as i16 as i32 * 96 / self.dpi as i32;
        let y = (lp >> 16) as i16 as i32 * 96 / self.dpi as i32;
        if x < 0
            || y < 0
            || x >= self.bounds[2] * 96 / self.dpi as i32
            || y >= self.bounds[3] * 96 / self.dpi as i32
        {
            return Action::None;
        }
        draw::hit(self, x, y)
    }
    unsafe fn handle(&mut self, h: HWND, m: u32, lp: LPARAM) {
        // A non-activating tool window can lose capture if the cursor leaves its client area.
        if m == WM_TIMER && self.down != Action::None && GetAsyncKeyState(VK_LBUTTON as i32) >= 0 {
            self.down = Action::None;
            ReleaseCapture();
            draw::paint(h, self);
        }
        match m {
            WM_RBUTTONUP => {
                self.mode = self.mode.right_click();
                self.hover = Action::None;
                self.layout(h);
            }
            REOPEN => {
                self.mode = Mode::Dot;
                self.hover = Action::None;
                self.layout(h);
            }
            WM_TIMER | WM_DISPLAYCHANGE | WM_DPICHANGED => self.layout(h),
            WM_LBUTTONDOWN => {
                let mut p = POINT::default();
                GetCursorPos(&mut p);
                self.start_y = p.y;
                self.offset = self.bounds[1] + self.bounds[3] / 2;
                self.down = self.hit(lp);
                self.dragged = false;
                SetCapture(h);
                draw::paint(h, self);
            }
            WM_MOUSEMOVE => {
                let mut p = POINT::default();
                GetCursorPos(&mut p);
                if (self.down == Action::Move
                    || (self.mode == Mode::Dot && self.down == Action::Expand))
                    && (p.y - self.start_y).abs() > scale(3, self.dpi)
                {
                    self.dragged = true;
                    if let Some((frame, _, _)) = self.host.frame(h, true) {
                        self.host.dy =
                            self.offset + p.y - self.start_y - (frame.top + frame.bottom) / 2;
                        self.layout(h);
                    }
                }
                let a = self.hit(lp);
                if self.hover != a {
                    self.hover = a;
                    draw::paint(h, self);
                }
                SetCursor(LoadCursorW(
                    null_mut(),
                    match a {
                        Action::Move => IDC_SIZENS,
                        Action::None => IDC_ARROW,
                        _ => IDC_HAND,
                    },
                ));
            }
            WM_LBUTTONUP => {
                let id = self.down;
                self.down = Action::None;
                ReleaseCapture();
                if !self.dragged && self.hit(lp) == id {
                    if matches!(
                        id,
                        Action::Generate | Action::Copy | Action::Score | Action::Folder
                    ) {
                        self.note_at = std::time::Instant::now();
                    }
                    self.run(h, id)
                }
                draw::paint(h, self);
            }
            WM_CAPTURECHANGED => {
                self.down = Action::None;
                draw::paint(h, self);
            }
            _ => (),
        }
    }
}
unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_ERASEBKGND => 1,
        WM_RBUTTONUP | WM_DISPLAYCHANGE | WM_DPICHANGED | WM_TIMER | WM_MOUSEMOVE
        | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_CAPTURECHANGED | REOPEN => {
            APP.with(|slot| {
                if let Ok(mut app) = slot.try_borrow_mut() {
                    if let Some(a) = app.as_mut() {
                        a.handle(h, m, lp)
                    }
                }
            });
            0
        }
        _ => DefWindowProcW(h, m, wp, lp),
    }
}
fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() == 3 && args[1] == "--generate" {
        let result = std::path::absolute(&args[2]).and_then(|root| Quiz::generate(&root));
        if result.is_err() {
            std::process::exit(1)
        }
        return;
    }
    let root = std::env::current_exe().unwrap().with_file_name("题库");
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let class = w!("BlindDock.Rust.Audio.v1");
        let existing = FindWindowW(class, null());
        if !existing.is_null() {
            PostMessageW(existing, REOPEN, 0, 0);
            return;
        }
        let instance = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            hIcon: LoadIconW(instance, 1usize as _),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TOPMOST,
            class,
            w!("BlindDock · 音频盲测"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if h.is_null() {
            MessageBoxW(
                null_mut(),
                w!("无法创建浮窗"),
                w!("BlindDock"),
                MB_OK | MB_ICONERROR,
            );
            return;
        }
        let mut a = App {
            host: Host::new(args.iter().any(|v| v == "--standalone")),
            quiz: Quiz::latest(&root),
            root,
            mode: if args.iter().any(|v| v == "--bar") {
                Mode::Bar
            } else if args.iter().any(|v| v == "--panel") {
                Mode::Panel
            } else {
                Mode::Dot
            },
            bounds: [0; 4],
            dpi: 96,
            hover: Action::None,
            down: Action::None,
            start_y: 0,
            dragged: false,
            offset: 0,
            note: None,
            error: false,
            note_at: std::time::Instant::now(),
        };
        a.layout(h);
        APP.with(|slot| slot.replace(Some(a)));
        SetTimer(h, 1, 75, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
