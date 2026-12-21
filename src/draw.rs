use super::*;
const BG: u32 = 0x171c28;
const HOT: u32 = 0x252e40;
const MINT: u32 = 0x61e5cf;
const GREY: u32 = 0x8b98ad;
fn rgb(v: u32) -> u32 {
    (v >> 16) | (v & 0xff00) | ((v & 255) << 16)
}
const BUTTONS: [(Action, [i32; 4]); 6] = [
    (Action::Fold, [141, 4, 30, 30]),
    (Action::Close, [171, 4, 28, 30]),
    (Action::Generate, [10, 38, 184, 36]),
    (Action::Copy, [10, 80, 58, 32]),
    (Action::Score, [73, 80, 58, 32]),
    (Action::Folder, [136, 80, 58, 32]),
];
fn action(mode: Mode, ready: bool, x: i32, y: i32) -> Action {
    match mode {
        Mode::Dot => Action::Expand,
        Mode::Bar => match x {
            0..=32 => Action::Expand,
            33..=66 => Action::Move,
            _ => Action::Fold,
        },
        Mode::Panel => {
            for (id, [l, t, w, h]) in BUTTONS {
                if x >= l && x < l + w && y >= t && y < t + h {
                    return if !ready && matches!(id, Action::Score | Action::Folder | Action::Copy)
                    {
                        Action::None
                    } else {
                        id
                    };
                }
            }
            if y < 36 {
                Action::Move
            } else {
                Action::None
            }
        }
    }
}
pub fn hit(a: &App, x: i32, y: i32) -> Action {
    action(a.mode, a.quiz.is_some(), x, y)
}
struct Canvas {
    dc: HDC,
    dpi: u32,
}
impl Canvas {
    fn s(&self, n: i32) -> i32 {
        scale(n, self.dpi)
    }
    unsafe fn rect(&self, [x, y, w, h]: [i32; 4], round: i32, c: u32) {
        let b = CreateSolidBrush(rgb(c));
        let old = SelectObject(self.dc, b);
        let p = SelectObject(self.dc, GetStockObject(NULL_PEN));
        RoundRect(
            self.dc,
            self.s(x),
            self.s(y),
            self.s(x + w) + 1,
            self.s(y + h) + 1,
            self.s(round * 2),
            self.s(round * 2),
        );
        SelectObject(self.dc, p);
        SelectObject(self.dc, old);
        DeleteObject(b);
    }
    unsafe fn stroke(&self, points: &[(i32, i32)], color: u32, width: i32) {
        let pen = CreatePen(PS_SOLID, self.s(width), rgb(color));
        let old = SelectObject(self.dc, pen);
        let p: Vec<_> = points
            .iter()
            .map(|(x, y)| POINT {
                x: self.s(*x),
                y: self.s(*y),
            })
            .collect();
        Polyline(self.dc, p.as_ptr(), p.len() as _);
        SelectObject(self.dc, old);
        DeleteObject(pen);
    }
    unsafe fn text(
        &self,
        [x, y, w, h]: [i32; 4],
        msg: &str,
        sz: i32,
        bold: bool,
        c: u32,
        center: bool,
    ) {
        let font = CreateFontW(
            -self.s(sz),
            0,
            0,
            0,
            if bold { 650 } else { 400 },
            0,
            0,
            0,
            1,
            0,
            0,
            4,
            0,
            w!("Microsoft YaHei UI"),
        );
        let old = SelectObject(self.dc, font);
        SetTextColor(self.dc, rgb(c));
        SetBkMode(self.dc, TRANSPARENT as i32);
        let mut r = RECT {
            left: self.s(x),
            top: self.s(y),
            right: self.s(x + w),
            bottom: self.s(y + h),
        };
        let msg: Vec<_> = msg.encode_utf16().collect();
        DrawTextW(
            self.dc,
            msg.as_ptr(),
            msg.len() as _,
            &mut r,
            DT_SINGLELINE
                | DT_VCENTER
                | DT_NOPREFIX
                | DT_END_ELLIPSIS
                | if center { DT_CENTER } else { DT_LEFT },
        );
        SelectObject(self.dc, old);
        DeleteObject(font);
    }
    unsafe fn arrow(&self, x: i32, y: i32, up: bool, col: u32) {
        let delta = if up { 1 } else { -1 };
        self.stroke(
            &[
                (x - 5, y + 2 * delta),
                (x, y - 3 * delta),
                (x + 5, y + 2 * delta),
            ],
            col,
            2,
        );
    }
    unsafe fn content(&self, ui: View) {
        let mode = ui.mode;
        let hot = |id| ui.hover == id;
        self.rect(
            [0, 0, 208, 126],
            0,
            if mode == Mode::Dot && hot(Action::Expand) {
                HOT
            } else {
                BG
            },
        );
        match mode {
            Mode::Dot => self.arrow(11, 11, true, MINT),
            Mode::Bar => {
                for (id, x) in [(Action::Expand, 16), (Action::Fold, 84)] {
                    if hot(id) {
                        self.rect([x - 12, 2, 24, 24], 12, HOT);
                    }
                    self.arrow(x, 14, id == Action::Expand, MINT);
                }
                for x in [44, 49, 54] {
                    for y in [11, 15] {
                        self.rect([x, y, 2, 2], 1, if hot(Action::Move) { MINT } else { GREY });
                    }
                }
            }
            Mode::Panel => {
                for (i, height) in [6, 12, 17, 10, 5].into_iter().enumerate() {
                    self.rect([13 + i as i32 * 4, 19 - height / 2, 2, height], 1, MINT);
                }
                let headline = ui.note.unwrap_or("音频盲测");
                self.text(
                    [38, 3, 106, 32],
                    headline,
                    if headline.chars().count() > 6 { 12 } else { 13 },
                    true,
                    if ui.error {
                        0xff968d
                    } else if ui.note.is_some() {
                        MINT
                    } else {
                        0xe9edf5
                    },
                    false,
                );
                if hot(Action::Fold) {
                    self.rect([144, 7, 24, 24], 12, HOT)
                }
                self.arrow(156, 19, false, MINT);
                let xcolor = if hot(Action::Close) { 0xff9a94 } else { GREY };
                self.stroke(&[(181, 15), (189, 23)], xcolor, 2);
                self.stroke(&[(181, 23), (189, 15)], xcolor, 2);
                self.rect(
                    BUTTONS[2].1,
                    9,
                    if ui.down == Action::Generate {
                        0x37bea9
                    } else if hot(Action::Generate) {
                        0x83f2df
                    } else {
                        MINT
                    },
                );
                self.text(BUTTONS[2].1, "生成并复制提示词", 14, true, 0x10272b, true);
                for ((id, b), label) in BUTTONS[3..].iter().zip(["再复制", "评分", "目录"]) {
                    self.rect(*b, 8, if hot(*id) { 0x354358 } else { 0x222a39 });
                    self.text(
                        *b,
                        label,
                        13,
                        false,
                        if ui.ready { 0xe2e7f1 } else { 0x8490a4 },
                        true,
                    );
                }
            }
        }
    }
}
struct View<'a> {
    mode: Mode,
    hover: Action,
    down: Action,
    ready: bool,
    note: Option<&'a str>,
    error: bool,
}
struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    pixels: *mut u32,
}
impl Surface {
    unsafe fn new(w: i32, h: i32) -> Option<Self> {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut raw = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut raw, null_mut(), 0);
        if bitmap.is_null() {
            DeleteDC(dc);
            return None;
        }
        let previous = SelectObject(dc, bitmap);
        Some(Self {
            dc,
            bitmap,
            previous,
            pixels: raw.cast(),
        })
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
// Rasterize the controls to an in-memory DIB. Only this app's own pixels are used.
unsafe fn render(ui: View, dpi: u32, w: i32, h: i32) -> Option<Surface> {
    let k = if dpi > 144 { 2 } else { 3 };
    let large = Surface::new(w * k, h * k)?;
    let output = Surface::new(w, h)?;
    let radius = scale(ui.mode.radius(), dpi).min(w / 2).min(h / 2) * k;
    Canvas {
        dc: large.dc,
        dpi: dpi * k as u32,
    }
    .content(ui);
    GdiFlush();
    let samples = (k * k) as u32;
    for y in 0..h {
        for x in 0..w {
            let (mut r, mut g, mut b, mut a) = (0, 0, 0, 0);
            for yy in y * k..(y + 1) * k {
                for xx in x * k..(x + 1) * k {
                    let dx = (radius * 2 - (xx * 2 + 1).min((w * k - xx) * 2 - 1)).max(0);
                    let dy = (radius * 2 - (yy * 2 + 1).min((h * k - yy) * 2 - 1)).max(0);
                    if dx * dx + dy * dy > 4 * radius * radius {
                        continue;
                    }
                    let p = *large.pixels.add((yy * w * k + xx) as usize);
                    r += (p >> 16) & 255;
                    g += (p >> 8) & 255;
                    b += p & 255;
                    a += 255;
                }
            }
            *output.pixels.add((y * w + x) as usize) = ((a / samples) << 24)
                | ((r / samples) << 16)
                | ((g / samples) << 8)
                | (b / samples);
        }
    }
    Some(output)
}
pub unsafe fn paint(h: HWND, a: &App) {
    let [x, y, w, height] = a.bounds;
    let ui = View {
        mode: a.mode,
        hover: a.hover,
        down: a.down,
        ready: a.quiz.is_some(),
        note: a.note.as_deref(),
        error: a.error,
    };
    let Some(surface) = render(ui, a.dpi, w, height) else {
        return;
    };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    UpdateLayeredWindow(
        h,
        null_mut(),
        &POINT { x, y },
        &SIZE { cx: w, cy: height },
        surface.dc,
        &POINT { x: 0, y: 0 },
        0,
        &blend,
        ULW_ALPHA,
    );
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gestures() {
        let dot = Mode::Dot;
        let panel = dot.select(action(dot, false, 11, 11));
        assert_eq!(panel, Mode::Panel);
        assert_eq!(panel.select(action(panel, false, 156, 19)), dot);
        assert_eq!(dot.right_click(), Mode::Bar);
        assert!(action(Mode::Bar, false, 50, 14) == Action::Move);
        assert!(action(Mode::Bar, false, 15, 14) == Action::Expand);
        assert!(action(Mode::Bar, false, 84, 14) == Action::Fold);
        for (id, [x, y, w, h]) in BUTTONS {
            assert!(action(panel, true, x + w / 2, y + h / 2) == id);
        }
        assert!(action(panel, false, 101, 96) == Action::None);
    }
    #[test]
    fn memory_preview() {
        for (mode, file) in [
            (Mode::Dot, "dot"),
            (Mode::Bar, "bar"),
            (Mode::Panel, "panel"),
        ] {
            let (w, h) = mode.size();
            let ui = View {
                mode,
                hover: Action::None,
                down: Action::None,
                ready: true,
                note: None,
                error: false,
            };
            unsafe {
                let surface = render(ui, 96, w, h).unwrap();
                let buf =
                    std::slice::from_raw_parts(surface.pixels.cast::<u8>(), (w * h * 4) as usize);
                assert_eq!(buf[3], 0);
                assert_eq!(buf[4 * ((h / 2) * w + w / 2) as usize + 3], 255);
                if let Some(folder) = std::env::var_os("BLINDDOCK_PREVIEW") {
                    std::fs::write(PathBuf::from(folder).join(format!("{file}.bgra")), buf)
                        .unwrap();
                }
            }
        }
    }
}
