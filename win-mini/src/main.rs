#![windows_subsystem = "windows"]
use std::{
    cell::RefCell,
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    sync::mpsc,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::*, Registry::*, RemoteDesktop::*, Threading::*},
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/icon.s")));
mod api;
mod settings;
mod tip;
use api::*;
fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn rgb(c: u32) -> u32 {
    (c & 0xff00) | ((c & 255) << 16) | (c >> 16)
}
unsafe fn font(size: i32, bold: bool, face: &str) -> HFONT {
    CreateFontW(
        -size,
        0,
        0,
        0,
        if bold { 700 } else { 400 },
        0,
        0,
        0,
        1,
        0,
        0,
        4,
        0,
        w(face).as_ptr(),
    )
}
unsafe fn label(dc: HDC, r: RECT, text: &str, f: HFONT, color: u32, style: u32) {
    let old = SelectObject(dc, f);
    SetTextColor(dc, rgb(color));
    SetBkMode(dc, 1);
    let mut area = r;
    DrawTextW(
        dc,
        w(text).as_ptr(),
        -1,
        &mut area,
        DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER | style,
    );
    SelectObject(dc, old);
}
unsafe fn bitmap(dc: HDC, n: i32) -> (HBITMAP, *mut u32) {
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = n;
    info.bmiHeader.biHeight = -n;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let mut p = null_mut();
    let b = CreateDIBSection(dc, &info, 0, &mut p, null_mut(), 0);
    (b, p.cast())
}
// Supersample the glyph mask and the clockwise arc together in premultiplied BGRA.
unsafe fn icon(pct: Option<u8>, week: bool, size: i32, warning: bool) -> HBITMAP {
    let m = 4;
    let n = size * m;
    let dc = CreateCompatibleDC(null_mut());
    let (large, p) = bitmap(dc, n);
    let (small, q) = bitmap(dc, size);
    if p.is_null() || q.is_null() {
        DeleteObject(large);
        DeleteObject(small);
        DeleteDC(dc);
        return null_mut();
    }
    let old = SelectObject(dc, large);
    PatBlt(dc, 0, 0, n, n, BLACKNESS);
    let txt = pct.map(|v| v.to_string()).unwrap_or_else(|| "–".into());
    let f = font(
        n * if pct == Some(100) { 37 } else { 48 } / 100,
        true,
        "Arial",
    );
    label(
        dc,
        RECT {
            left: 0,
            right: n,
            top: 0,
            bottom: n,
        },
        &txt,
        f,
        0xffffff,
        DT_CENTER,
    );
    GdiFlush();
    SelectObject(dc, old);
    DeleteObject(f);
    let angle = pct.unwrap_or(0) as f32 * std::f32::consts::TAU / 100.;
    let (sx, sy) = angle.sin_cos();
    for y in 0..size {
        for x in 0..size {
            let mut sums = [0u32; 4];
            for j in y * m..(y + 1) * m {
                for i in x * m..(x + 1) * m {
                    let a = (2 * i + 1 - n) as f32 / n as f32;
                    let b = (n - 2 * j - 1) as f32 / n as f32;
                    let r = (a * a + b * b).sqrt();
                    if r > 1. {
                        continue;
                    }
                    let ink = *p.add((j * n + i) as usize) & 255;
                    let active = pct.is_some_and(|v| v > 0)
                        && (a.atan2(b).rem_euclid(std::f32::consts::TAU) < angle
                            || (a * a + (b - 0.827).powi(2) < 0.029)
                            || ((a - sx * 0.827).powi(2) + (b - sy * 0.827).powi(2) < 0.029));
                    let base = if r < 0.655 {
                        0x0b0e11
                    } else if warning {
                        if active {
                            0xff922b
                        } else {
                            0xa45116
                        }
                    } else if !active {
                        0x45494c
                    } else if week {
                        0x2ed66b
                    } else {
                        0x2ea1f6
                    };
                    for k in 0..3 {
                        sums[k] += ink + ((base >> (8 * k)) & 255u32) * (255 - ink) / 255
                    }
                    sums[3] += 255;
                }
            }
            *q.add((y * size + x) as usize) = sums
                .iter()
                .enumerate()
                .fold(0u32, |v, (k, s)| v | ((s / 16) << (8 * k)));
        }
    }
    DeleteObject(large);
    DeleteDC(dc);
    small
}
fn pos_file() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap())
        .join("AmazeyinQuota/float.json")
}
const DEFAULT_W: i32 = MIN_W;
const MIN_W: i32 = 72;
const MAX_W: i32 = 276;
fn dims(width: i32, d: i32) -> (i32, i32) {
    let b = dpi(width, d);
    (b, (b * 12 + 11) / 23)
}
fn previous() -> (POINT, i32, u8) {
    let a = std::fs::read(pos_file())
        .ok()
        .and_then(|v| serde_json::from_slice::<Vec<i32>>(&v).ok())
        .unwrap_or_default();
    match a.as_slice() {
        [x, y, rest @ ..] => (
            POINT { x: *x, y: *y },
            rest.first()
                .copied()
                .unwrap_or(DEFAULT_W)
                .clamp(MIN_W, MAX_W),
            rest.get(1).copied().unwrap_or(50).clamp(0, 100) as u8,
        ),
        _ => (
            POINT {
                x: i32::MIN,
                y: i32::MIN,
            },
            DEFAULT_W,
            50,
        ),
    }
}
#[derive(Copy, Clone)]
struct Grip(i32, i32);
impl Grip {
    fn at(x: i32, y: i32, width: i32, d: i32) -> Self {
        let (b, h) = dims(width, d);
        let side = |a: i32, n: i32, k: i32| {
            if a < k {
                -1
            } else if a >= n - k {
                1
            } else {
                0
            }
        };
        let mut g = Self(side(x, b, dpi(5, d)), side(y, h, dpi(5, d)));
        if g.0 != 0 || g.1 != 0 {
            g = Self(side(x, b, dpi(10, d)), side(y, h, dpi(10, d)));
        }
        g
    }
    fn cursor(self) -> *const u16 {
        match self {
            Self(0, 0) => IDC_ARROW,
            Self(0, _) => IDC_SIZENS,
            Self(_, 0) => IDC_SIZEWE,
            Self(x, y) if x == y => IDC_SIZENWSE,
            _ => IDC_SIZENESW,
        }
    }
    fn adjust(self, p: POINT, width: i32, dx: i32, dy: i32, d: i32) -> (POINT, i32) {
        if self.0 == 0 && self.1 == 0 {
            return (
                POINT {
                    x: p.x + dx,
                    y: p.y + dy,
                },
                width,
            );
        }
        let (b, h) = dims(width, d);
        let (a, c) = (self.0 as f64, self.1 as f64 * 12. / 23.);
        let delta = (dx as f64 * a + dy as f64 * c) / (a * a + c * c);
        let next = (width + (delta * 96. / d as f64).round() as i32).clamp(MIN_W, MAX_W);
        let (nb, nh) = dims(next, d);
        (
            POINT {
                x: p.x + (b - nb) * (1 - self.0) / 2,
                y: p.y + (h - nh) * (1 - self.1) / 2,
            },
            next,
        )
    }
}
// Fractional coverage at each corner. The surface uses premultiplied BGRA.
fn round_surface(pixels: &mut [u32], b: i32, h: i32, transparency: u8) {
    let radius = h as f32 * 0.245;
    // Alpha 1 keeps dragging and the resize grips usable even when visually clear.
    let bg = ((100 - transparency) as u32 * 255 / 100).max(1);
    for y in 0..h {
        for x in 0..b {
            let dx = (radius - x.min(b - 1 - x) as f32 - 0.5).max(0.);
            let dy = (radius - y.min(h - 1 - y) as f32 - 0.5).max(0.);
            let alpha =
                ((radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0., 1.) * 255.).round() as u32;
            let px = &mut pixels[(y * b + x) as usize];
            let fg = *px >> 24;
            let composite = fg + ((255 - fg) * bg + 127) / 255;
            *px = (*px & 0xffffff) | (((composite * alpha + 127) / 255) << 24);
        }
    }
}

fn constrain(r: RECT, pt: POINT, w: i32, h: i32) -> POINT {
    POINT {
        x: pt.x.clamp(r.left, (r.right - w).max(r.left)),
        y: pt.y.clamp(r.top, (r.bottom - h).max(r.top)),
    }
}
fn dragging(moved: bool, dx: i32, dy: i32) -> bool {
    moved || dx.abs() + dy.abs() > 3
}
unsafe fn area(pt: POINT) -> RECT {
    let mut m: MONITORINFO = zeroed();
    m.cbSize = size_of::<MONITORINFO>() as _;
    GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut m);
    m.rcWork
}
const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
fn startup(set: Option<bool>) -> bool {
    unsafe {
        let name = w("AmazeyinBarRust");
        let path = w(RUN);
        if let Some(on) = set {
            if on {
                let Ok(p) = std::env::current_exe() else {
                    return false;
                };
                let data = w(&format!("\"{}\" --quiet", p.display()));
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    path.as_ptr(),
                    name.as_ptr(),
                    REG_SZ,
                    data.as_ptr().cast(),
                    (data.len() * 2) as _,
                );
            } else {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, path.as_ptr(), name.as_ptr());
            }
        }
        let mut n = 0;
        RegGetValueW(
            HKEY_CURRENT_USER,
            path.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            &mut n,
        ) == 0
    }
}
fn pct(x: Option<u8>) -> String {
    x.map(|p| format!("{p}%")).unwrap_or_else(|| "—".into())
}
fn dpi(n: i32, s: i32) -> i32 {
    (n * s + 48) / 96
}
const DEFAULT_MINUTES: u32 = 5;
fn minutes(raw: &str) -> Option<u32> {
    raw.trim()
        .parse::<u32>()
        .ok()
        .filter(|m| (1..=1440).contains(m))
}
fn interval_file() -> std::path::PathBuf {
    pos_file().with_file_name("refresh-minutes.txt")
}
fn read_minutes() -> u32 {
    std::fs::read_to_string(interval_file())
        .ok()
        .and_then(|s| minutes(&s))
        .unwrap_or(DEFAULT_MINUTES)
}
fn ms(m: u32) -> u32 {
    m * 60_000
}
struct App {
    tip: HWND,
    hover: Option<usize>,
    keyboard: Option<usize>,
    pressed: Option<usize>,
    h: HWND,
    scale: i32,
    edits: [HWND; 3],
    interval: u32,
    editfont: HFONT,
    c: Config,
    data: Data,
    idx: usize,
    offset: usize,
    locked: bool,
    setup: bool,
    demo: bool,
    status: String,
    worker: Option<mpsc::Receiver<R<Data>>>,
    compact: bool,
    anchor: POINT,
    width: i32,
    transparency: u8,
    failed: bool,
    drag: Option<(POINT, POINT, bool, Grip, i32)>,
    top: bool,
    auto: bool,
    dark: bool,
}
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}
unsafe fn edit_text(h: HWND) -> String {
    let mut b = [0u16; 1024];
    let n = GetWindowTextW(h, b.as_mut_ptr(), 1024);
    String::from_utf16_lossy(&b[..n as usize])
        .trim()
        .to_string()
}
impl App {
    unsafe fn new(h: HWND) -> Self {
        let (anchor, width, transparency) = previous();
        let scale = GetDpiForWindow(h) as i32;
        let editfont = font(dpi(14, scale), false, "Microsoft YaHei UI");
        let edits = [0, 1, 2].map(|i| {
            let (l, t, b, height) = settings::field(i, scale);
            let e = CreateWindowExW(
                0,
                w("EDIT").as_ptr(),
                null(),
                WS_CHILD
                    | WS_TABSTOP
                    | ES_AUTOHSCROLL as u32
                    | if i == 1 {
                        ES_PASSWORD as u32
                    } else if i == 2 {
                        (ES_NUMBER | ES_CENTER) as u32
                    } else {
                        0
                    },
                l,
                t,
                b,
                height,
                h,
                (i + 1) as _,
                null_mut(),
                null(),
            );
            SendMessageW(e, WM_SETFONT, editfont as _, 1);
            SendMessageW(e, 0xc5, if i == 2 { 5 } else { 512 }, 0);
            if i == 1 {
                SendMessageW(e, 0xcc, 0x2022, 0);
            }
            e
        });
        let mut light = 1u32;
        let mut cb = 4;
        RegGetValueW(
            HKEY_CURRENT_USER,
            w("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize").as_ptr(),
            w("AppsUseLightTheme").as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut light as *mut u32).cast(),
            &mut cb,
        );
        let c = load();
        settings::DARK.set(light == 0);
        Self {
            h,
            tip: null_mut(),
            hover: None,
            keyboard: None,
            pressed: None,
            scale,
            edits,
            interval: read_minutes(),
            editfont,
            c,
            data: Data {
                rows: vec![],
                group: None,
            },
            idx: 0,
            offset: 0,
            locked: false,
            setup: false,
            demo: false,
            status: String::new(),
            worker: None,
            compact: true,
            anchor,
            width,
            transparency,
            failed: false,
            drag: None,
            top: true,
            auto: startup(None),
            dark: light == 0,
        }
    }
    unsafe fn edge(&self) -> Grip {
        let mut p = zeroed();
        GetCursorPos(&mut p);
        ScreenToClient(self.h, &mut p);
        Grip::at(p.x, p.y, self.width, self.scale)
    }
    fn persist(&self) {
        let path = pos_file();
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        let _ = std::fs::write(
            path,
            format!(
                "[{},{},{},{}]",
                self.anchor.x, self.anchor.y, self.width, self.transparency
            ),
        );
    }
    unsafe fn place(&mut self) {
        if self.locked {
            return;
        }
        let s = |x| dpi(x, self.scale);
        let mut pt = self.anchor;
        if pt.x == i32::MIN {
            GetCursorPos(&mut pt);
            let r = area(pt);
            pt.x = r.right - s(126);
            pt.y = r.bottom - s(120);
        }
        let r = area(pt);
        let (b, h) = dims(self.width, self.scale);
        self.anchor = constrain(r, pt, b, h);
        for e in self.edits {
            ShowWindow(
                e,
                if !self.compact && self.setup {
                    SW_SHOW
                } else {
                    SW_HIDE
                },
            );
        }
        let z = if self.top {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        let style = GetWindowLongW(self.h, GWL_EXSTYLE) as u32;
        if self.compact {
            if style & WS_EX_LAYERED == 0 {
                SetWindowRgn(self.h, null_mut(), 0);
                SetWindowLongW(self.h, GWL_EXSTYLE, (style | WS_EX_LAYERED) as i32);
            }
            self.floating();
            SetWindowPos(
                self.h,
                z,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | SWP_NOACTIVATE,
            );
        } else {
            if style & WS_EX_LAYERED != 0 {
                SetWindowLongW(self.h, GWL_EXSTYLE, (style & !WS_EX_LAYERED) as i32);
            }
            let (b, h) = (s(416), s(self.panel_height()));
            let p = constrain(r, self.anchor, b, h);
            SetWindowRgn(
                self.h,
                CreateRoundRectRgn(0, 0, b + 1, h + 1, s(22), s(22)),
                0,
            );
            SetWindowPos(
                self.h,
                z,
                p.x,
                p.y,
                b,
                h,
                SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            self.update()
        }
    }

    unsafe fn show(&mut self) {
        self.hide_tip();
        self.compact = false;
        self.place();
        SetForegroundWindow(self.h);
    }
    unsafe fn fold(&mut self) {
        if self.setup && !self.c.key.is_empty() {
            self.settings(false);
            self.sync(false);
        }
        self.compact = true;
        self.hover = None;
        self.drag = None;
        self.place()
    }
    unsafe fn floating(&self) {
        if self.locked || self.anchor.x == i32::MIN {
            return;
        }
        let (b, h) = dims(self.width, self.scale);
        let dc = CreateCompatibleDC(null_mut());
        let (image, p) = bitmap(dc, b);
        if p.is_null() {
            DeleteObject(image);
            DeleteDC(dc);
            return;
        }
        let old = SelectObject(dc, image);
        PatBlt(dc, 0, 0, b, h, BLACKNESS);
        let src = CreateCompatibleDC(dc);
        let n = (h * 3 + 1) / 4;
        let margin = (h - n) / 2;
        for i in 0..2 {
            let j = if self.c.swap { 1 - i } else { i };
            let level = self.data.rows.get(self.idx).and_then(|r| r.display(j));
            let warning = self.failed || self.data.rows.get(self.idx).is_some_and(|a| a.warn);
            let ring = icon(level, j == 1, n, warning);
            if ring.is_null() {
                continue;
            }
            let prev = SelectObject(src, ring);
            BitBlt(
                dc,
                if i == 0 { margin } else { b - margin - n },
                margin,
                n,
                n,
                src,
                0,
                0,
                SRCCOPY,
            );
            SelectObject(src, prev);
            DeleteObject(ring);
        }
        GdiFlush();
        round_surface(
            std::slice::from_raw_parts_mut(p, (b * h) as usize),
            b,
            h,
            self.transparency,
        );
        #[cfg(test)]
        if self.demo && b == 184 {
            let pix = |x, y| *p.add((y * b + x) as usize);
            assert_eq!(
                pix(92, 48) >> 24,
                if self.transparency == 100 { 1 } else { 127 }
            );
            for x in [75, 161] {
                let color = pix(x, 48);
                assert_eq!(color >> 24, 255);
                if self.failed {
                    assert!((color >> 16) & 255 > 240 && color & 255 < 80)
                }
            }
        }
        #[cfg(test)]
        if self.demo && std::env::var_os("RENDER_SAMPLE").is_some() {
            std::fs::write(
                format!(
                    "target/view-{b}-{h}-{}-{}.bgra",
                    self.failed, self.transparency
                ),
                std::slice::from_raw_parts(p.cast::<u8>(), (b * h * 4) as usize),
            )
            .unwrap();
        }
        let blend = BLENDFUNCTION {
            BlendOp: 0,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: 1,
        };
        let ok = UpdateLayeredWindow(
            self.h,
            null_mut(),
            &self.anchor,
            &SIZE { cx: b, cy: h },
            dc,
            &POINT { x: 0, y: 0 },
            0,
            &blend,
            ULW_ALPHA,
        );
        SelectObject(dc, old);
        DeleteObject(image);
        DeleteDC(src);
        DeleteDC(dc);
        #[cfg(test)]
        assert_ne!(ok, 0, "layered window error {}", GetLastError());
        if ok == 0 {
            PostMessageW(self.h, WM_APP + 7, 0, 0);
        }
    }

    unsafe fn settings(&mut self, open: bool) {
        self.worker = None;
        KillTimer(self.h, 2);
        self.setup = open;
        self.keyboard = None;
        self.hover = None;
        self.pressed = None;
        if open {
            self.data.rows.clear();
            self.idx = 0;
            self.offset = 0;
            self.demo = false;
            self.failed = false;
            self.status = settings::HINT.into();
            SetWindowTextW(self.edits[2], w(&self.interval.to_string()).as_ptr());
            SetWindowTextW(self.edits[0], w(&self.c.host).as_ptr());
            SetWindowTextW(self.edits[1], w(&self.c.key).as_ptr());
        } else {
            SetWindowTextW(self.edits[1], w("").as_ptr());
        }
        for e in self.edits {
            ShowWindow(e, if open { SW_SHOW } else { SW_HIDE });
        }
        if !self.compact {
            self.place()
        } else {
            self.update()
        }
    }
    unsafe fn update(&self) {
        if self.compact {
            if GetWindowLongW(self.h, GWL_EXSTYLE) as u32 & WS_EX_LAYERED != 0 {
                self.floating();
            }
        } else {
            InvalidateRect(self.h, null(), 0);
        }
    }
    unsafe fn apply_interval(&mut self) -> bool {
        let Some(value) = minutes(&edit_text(self.edits[2])) else {
            self.status = "请输入 1 到 1440 之间的整数分钟数".into();
            self.update();
            SetFocus(self.edits[2]);
            return false;
        };
        let path = interval_file();
        if std::fs::create_dir_all(path.parent().unwrap())
            .and_then(|_| std::fs::write(&path, value.to_string()))
            .is_err()
        {
            self.status = "保存刷新间隔失败".into();
            self.update();
            return false;
        }
        self.interval = value;
        SetTimer(self.h, 3, ms(value), None);
        self.status = format!("已保存 · 每 {value} 分钟自动刷新");
        self.update();
        true
    }
    unsafe fn sync(&mut self, force: bool) {
        if self.locked || self.worker.is_some() || self.demo || self.setup {
            return;
        }
        if let Err(e) = validate(&self.c) {
            self.settings(true);
            self.status = e.into();
            return;
        }
        SetTimer(self.h, 3, ms(self.interval), None);
        self.status = "正在同步额度…".into();
        let (tx, rx) = mpsc::channel();
        let c = self.c.clone();
        std::thread::spawn(move || {
            let _ = tx.send(fetch(&c, force));
        });
        self.worker = Some(rx);
        SetTimer(self.h, 2, 120, None);
        self.update()
    }
    unsafe fn poll(&mut self) {
        let Some(rx) = &self.worker else { return };
        let result = match rx.try_recv() {
            Ok(v) => v,
            Err(mpsc::TryRecvError::Empty) => return,
            _ => Err("查询线程已停止"),
        };
        self.worker = None;
        KillTimer(self.h, 2);
        let old_height = self.panel_height();
        match result {
            Ok(mut d) => {
                self.failed = false;
                d.remember(&mut self.c);
                let changed = self.data.rows.len() != d.rows.len();
                self.data = d;
                self.idx = self
                    .data
                    .rows
                    .iter()
                    .position(|a| a.name == self.c.pick)
                    .unwrap_or(0);
                if changed {
                    self.offset = self.idx / 3 * 3
                }
                self.c.pick = self.data.rows[self.idx].name.clone();
                self.status = format!(
                    "{}{} 个账号  ·  每 {} 分钟同步",
                    self.data
                        .group
                        .map(|g| format!("分组 {g}   ·   "))
                        .unwrap_or_default(),
                    self.data.rows.len(),
                    self.interval
                );
                if self
                    .data
                    .rows
                    .iter()
                    .any(|a| a.windows.iter().any(|x| x.pct.is_some()))
                {
                    if let Err(e) = save(&self.c) {
                        self.status = e.into()
                    }
                } else {
                    if load().key == self.c.key {
                        let _ = save(&self.c);
                    }
                    self.status = "暂无有效快照，请手动刷新".into()
                }
            }
            Err(e) => {
                self.failed = true;
                let had = !self.c.cache.is_null();
                self.data = self.c.fallback(e);
                if had && self.c.cache.is_null() {
                    let _ = save(&self.c);
                }
                self.idx = self
                    .data
                    .rows
                    .iter()
                    .position(|r| r.name == self.c.pick)
                    .unwrap_or(0);
                self.offset = self.idx / 3 * 3;
                self.status = if self.data.rows.is_empty() {
                    e.into()
                } else {
                    format!("刷新失败 · 显示上次额度 · {e}")
                };
            }
        }
        if !self.tip.is_null() {
            self.show_tip()
        }
        if !self.compact && old_height != self.panel_height() {
            self.place()
        } else {
            self.update()
        }
    }
    unsafe fn menu(&mut self) {
        let m = CreatePopupMenu();
        let alpha = CreatePopupMenu();
        for t in [0usize, 25, 50, 75, 100] {
            AppendMenuW(
                alpha,
                if t == self.transparency as usize {
                    MF_CHECKED
                } else {
                    0
                },
                100 + t,
                w(&format!("{t}%")).as_ptr(),
            );
        }
        AppendMenuW(m, MF_POPUP, alpha as usize, w("背景透明度").as_ptr());
        for (id, text) in [
            (
                1,
                if self.compact {
                    "显示额度"
                } else {
                    "收起详情"
                },
            ),
            (8, "始终置顶"),
            (9, "恢复默认大小"),
            (2, "立即刷新"),
            (3, "交换左右"),
            (4, "连接设置"),
            (5, "开机自启"),
            (6, "深色模式"),
            (7, "退出"),
        ] {
            let checked = (id == 5 && self.auto) || (id == 6 && self.dark) || (id == 8 && self.top);
            AppendMenuW(
                m,
                if checked { MF_CHECKED } else { 0 },
                id,
                w(text).as_ptr(),
            );
        }
        let mut p = zeroed();
        GetCursorPos(&mut p);
        SetForegroundWindow(self.h);
        let id = TrackPopupMenu(
            m,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            self.h,
            null(),
        );
        DestroyMenu(m);
        match id {
            100..=200 => {
                self.transparency = (id - 100) as u8;
                self.persist();
                self.update()
            }
            1 => {
                if self.compact {
                    self.show()
                } else {
                    self.fold()
                }
            }
            8 => {
                self.top = !self.top;
                self.place()
            }
            2 => self.sync(true),
            3 => {
                self.c.swap = !self.c.swap;
                if !self.demo && !self.setup && !self.data.rows.is_empty() {
                    let _ = save(&self.c);
                }
                self.update()
            }
            4 => {
                self.settings(true);
                self.show()
            }
            5 => self.auto = startup(Some(!self.auto)),
            6 => {
                self.dark = !self.dark;
                settings::DARK.set(self.dark);
                for e in self.edits {
                    InvalidateRect(e, null(), 1);
                }
                self.update()
            }
            9 => {
                self.width = DEFAULT_W;
                self.place();
                self.persist();
            }
            7 => {
                PostMessageW(self.h, WM_APP + 5, 0, 0);
            }
            _ => (),
        }
    }

    unsafe fn setup_action(&mut self, i: usize) {
        self.pressed = None;
        self.hover = None;
        match i {
            settings::BACK => {
                self.settings(false);
                self.sync(false)
            }
            settings::CLOSE => self.fold(),
            settings::SAVE => {
                self.apply_interval();
            }
            settings::CONNECT => {
                let c = Config {
                    host: edit_text(self.edits[0]),
                    key: edit_text(self.edits[1]),
                    pick: String::new(),
                    swap: self.c.swap,
                    cache: Default::default(),
                };
                if let Err(e) = validate(&c) {
                    self.status = e.into();
                    self.update();
                    return;
                }
                if !self.apply_interval() {
                    return;
                }
                if self.c.host != c.host || self.c.key != c.key {
                    self.c = c;
                }
                self.data.rows.clear();
                self.settings(false);
                self.sync(false)
            }
            settings::DEMO => {
                self.settings(false);
                self.demo = true;
                self.data = demo();
                self.idx = 0;
                self.offset = 0;
                self.status = "示例数据   ·   未连接实际账号".into();
                self.place()
            }
            settings::CLEAR => {
                if MessageBoxW(
                    self.h,
                    w("清除本机保存的连接和额度快照？服务器上的密钥仍然有效。").as_ptr(),
                    w("清除连接").as_ptr(),
                    MB_OKCANCEL | MB_ICONWARNING | MB_DEFBUTTON2,
                ) != IDOK
                {
                    return;
                }
                self.c = Config {
                    host: HOST.into(),
                    ..Default::default()
                };
                self.data.rows.clear();
                self.settings(true);
                self.status = if save(&self.c).is_ok() {
                    "已清除 Rust 版连接信息"
                } else {
                    "清除失败"
                }
                .into();
                self.update()
            }
            _ => self.setup_focus(i),
        }
    }
    unsafe fn click(&mut self, x: i32, y: i32) {
        if self.setup {
            let pressed = self.pressed.take();
            if let Some(i) = settings::hit(x, y) {
                if pressed == Some(i) {
                    self.setup_action(i)
                }
            }
            self.update();
            return;
        }
        match self.detail_hit(x, y) {
            Some(0) => self.sync(true),
            Some(1) => self.settings(true),
            Some(2) => self.fold(),
            Some(3) => self.page(false),
            Some(4) => self.page(true),
            Some(5) => {
                PostMessageW(self.h, WM_APP + 5, 0, 0);
            }
            None => (),
            Some(id) => {
                let idx = self.offset + id - 6;
                if let Some(a) = self.data.rows.get(idx) {
                    self.idx = idx;
                    if !self.demo {
                        self.c.pick = a.name.clone();
                        if let Err(e) = save(&self.c) {
                            self.status = e.into()
                        }
                    }
                    self.update()
                }
            }
        }
    }
    unsafe fn page(&mut self, next: bool) {
        if next {
            if self.offset + 3 < self.data.rows.len() {
                self.offset += 3
            }
        } else {
            self.offset = self.offset.saturating_sub(3)
        }
        self.update()
    }
}

impl App {
    unsafe fn paint(&self) {
        let mut ps = zeroed();
        let target = BeginPaint(self.h, &mut ps);
        let dc = CreateCompatibleDC(target);
        let s = |x| dpi(x, self.scale);
        let (width, height) = (s(416), s(self.panel_height()));
        let image = CreateCompatibleBitmap(target, width, height);
        let old = SelectObject(dc, image);
        self.panel_paint(dc);
        BitBlt(target, 0, 0, width, height, dc, 0, 0, SRCCOPY);
        SelectObject(dc, old);
        DeleteObject(image);
        DeleteDC(dc);
        EndPaint(self.h, &ps);
    }
    unsafe fn event(&mut self, msg: u32, wp: usize, lp: isize) -> bool {
        let h = self.h;

        match msg {
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_CLOSE | WM_WTSSESSION_CHANGE
            | WM_DISPLAYCHANGE | WM_DPICHANGED => self.hide_tip(),
            _ => {}
        }
        match msg {
            WM_MOUSEMOVE if self.compact && self.drag.is_none() && self.tip.is_null() => {
                let mut ev = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as _,
                    dwFlags: TME_HOVER | TME_LEAVE,
                    hwndTrack: h,
                    dwHoverTime: 250,
                };
                TrackMouseEvent(&mut ev);
            }
            0x02a1 if self.compact => self.show_tip(),
            0x02a3 if self.compact => self.hide_tip(),
            WM_PAINT => {
                if self.compact {
                    ValidateRect(h, null());
                } else {
                    self.paint()
                }
            }
            WM_ERASEBKGND => {}
            WM_TIMER if wp == 2 => self.poll(),
            WM_TIMER if wp == 1 => {
                self.update();
                if !self.tip.is_null() {
                    self.show_tip()
                }
            }
            WM_TIMER if wp == 3 => self.sync(false),
            WM_COMMAND if lp == self.edits[0] as isize && wp >> 16 == EN_CHANGE as usize => {
                SetWindowTextW(self.edits[1], w("").as_ptr());
            }

            WM_COMMAND if self.setup && [0x100, 0x200].contains(&(wp >> 16)) => {
                if wp >> 16 == 0x100 {
                    self.keyboard = None;
                }
                self.update();
            }
            WM_MOUSEMOVE if !self.compact => {
                let (x, y) = (
                    (lp as i16 as i32) * 96 / self.scale,
                    ((lp >> 16) as i16 as i32) * 96 / self.scale,
                );
                let i = if self.setup {
                    settings::hit(x, y)
                } else {
                    self.detail_hit(x, y)
                };
                if i != self.hover {
                    self.hover = i;
                    self.update();
                }
                if i.is_some() {
                    let mut ev = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: h,
                        dwHoverTime: 0,
                    };
                    TrackMouseEvent(&mut ev);
                }
            }
            0x02a3 if !self.compact => {
                self.hover = None;
                self.update();
            }
            WM_LBUTTONDOWN if self.setup && !self.compact => {
                let i = settings::hit(
                    (lp as i16 as i32) * 96 / self.scale,
                    ((lp >> 16) as i16 as i32) * 96 / self.scale,
                );
                self.pressed = i;
                self.keyboard = None;
                if let Some(idx) = i {
                    if idx >= 6 {
                        self.setup_focus(idx);
                    } else {
                        SetFocus(h);
                        SetCapture(h);
                    }
                }
                self.update();
            }
            WM_LBUTTONUP if self.setup && !self.compact => {
                if GetCapture() == h {
                    ReleaseCapture();
                }
                self.click(
                    (lp as i16 as i32) * 96 / self.scale,
                    ((lp >> 16) as i16 as i32) * 96 / self.scale,
                );
            }
            WM_RBUTTONUP => self.menu(),
            WM_SETCURSOR if self.compact => {
                let grip = self.drag.map(|g| g.3).unwrap_or_else(|| self.edge());
                SetCursor(LoadCursorW(null_mut(), grip.cursor()));
            }
            WM_LBUTTONDOWN if self.compact => {
                let mut p = zeroed();
                GetCursorPos(&mut p);
                let grip = self.edge();
                SetCapture(h);
                self.drag = Some((p, self.anchor, false, grip, self.width));
            }
            WM_MOUSEMOVE if self.drag.is_some() => {
                let (start, orig, moved, grip, width) = self.drag.unwrap();
                let mut p = zeroed();
                GetCursorPos(&mut p);
                let (dx, dy) = (p.x - start.x, p.y - start.y);
                if dragging(moved, dx, dy) {
                    self.drag = Some((start, orig, true, grip, width));
                    let (pt, next) = grip.adjust(orig, width, dx, dy, self.scale);
                    self.anchor = pt;
                    if self.width != next {
                        self.width = next;
                        self.floating();
                    } else {
                        SetWindowPos(
                            h,
                            null_mut(),
                            pt.x,
                            pt.y,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                }
            }
            WM_CAPTURECHANGED => {
                if self.pressed.take().is_some() {
                    self.update();
                }
                if self.drag.take().is_some() {
                    self.place();
                    self.persist();
                }
            }
            WM_LBUTTONUP if self.compact => {
                let gesture = self.drag.take();
                ReleaseCapture();
                if let Some((_, _, moved, _, _)) = gesture {
                    if moved {
                        self.place();
                        self.persist();
                    } else {
                        self.show()
                    }
                }
            }

            m if m == WM_APP + 7 => {
                if self.compact {
                    self.show();
                }
            }
            WM_DISPLAYCHANGE => self.place(),
            WM_LBUTTONUP => self.click(
                (lp as i32 & 65535) * 96 / self.scale,
                ((lp as i32 >> 16) & 65535) * 96 / self.scale,
            ),
            WM_MOUSEWHEEL => self.page(((wp >> 16) as i16) < 0),
            WM_CLOSE => {
                self.fold();
            }
            WM_WTSSESSION_CHANGE => {
                if wp == 7 {
                    self.locked = true;
                    self.worker = None;
                    KillTimer(h, 2);
                    ShowWindow(h, SW_HIDE);
                    self.update()
                } else if wp == 8 {
                    self.locked = false;
                    self.fold();
                    self.update();
                    self.sync(false)
                }
            }
            m if m == WM_APP + 5 => {
                self.locked = true;
                self.update();
                WTSUnRegisterSessionNotification(h);
                PostQuitMessage(0);
            }
            WM_DPICHANGED => {
                self.scale = (wp & 65535) as i32;
                let newfont = font(dpi(14, self.scale), false, "Microsoft YaHei UI");
                for (i, e) in self.edits.iter().enumerate() {
                    let (l, t, b, height) = settings::field(i, self.scale);
                    MoveWindow(*e, l, t, b, height, 1);
                    SendMessageW(*e, WM_SETFONT, newfont as _, 1);
                }
                DeleteObject(self.editfont);
                self.editfont = newfont;
                self.place();
                self.update()
            }
            _ => return false,
        }
        true
    }
}
unsafe extern "system" fn proc(h: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    if msg == WM_CTLCOLOREDIT {
        return settings::edit_brush(wp as HDC);
    }
    if APP.with(|a| {
        a.try_borrow_mut()
            .ok()
            .and_then(|mut v| v.as_mut().map(|app| app.event(msg, wp, lp)))
            .unwrap_or(false)
    }) {
        if msg == WM_SETCURSOR {
            1
        } else {
            0
        }
    } else {
        DefWindowProcW(h, msg, wp, lp)
    }
}
fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let args: Vec<_> = std::env::args().collect();
        let check = args.iter().any(|x| x == "--check");
        if check {
            let c = load();
            if validate(&c) != Ok(false) {
                std::process::exit(2)
            }
            match fetch(&c, false) {
                Ok(data) => {
                    println!(
                        "group={:?} count={} 5h={} 7d={}",
                        data.group,
                        data.rows.len(),
                        data.rows
                            .iter()
                            .filter(|x| x.windows[0].left().is_some())
                            .count(),
                        data.rows
                            .iter()
                            .filter(|x| x.windows[1].left().is_some())
                            .count()
                    );
                    return;
                }
                Err(e) => {
                    eprintln!("{}", e);
                    std::process::exit(3)
                }
            }
        }
        let class = w("AmazeyinBar.Rust.v1");
        let inst = GetModuleHandleW(null());
        let mutex = CreateMutexW(null(), 0, w("Local\\AmazeyinBar.Rust.v1").as_ptr());
        if !mutex.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
            let old = FindWindowW(class.as_ptr(), null());
            if !old.is_null() {
                ShowWindow(old, SW_SHOW);
                SetForegroundWindow(old);
            }
            return;
        }
        let wc = WNDCLASSW {
            style: 0,
            hIcon: LoadIconW(inst, 1 as *const u16),
            hInstance: inst,
            lpfnWndProc: Some(proc),
            lpszClassName: class.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..zeroed()
        };
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class.as_ptr(),
            w("AmazeyinBar · Rust").as_ptr(),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            416,
            558,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        if h.is_null() {
            return;
        }
        let mut app = App::new(h);

        if args.iter().any(|s| s == "--demo") {
            app.demo = true;
            app.data = demo();
            app.status = "示例数据".into();
            app.update()
        } else if app.c.key.is_empty() || args.iter().any(|s| s == "--settings") {
            app.settings(true)
        } else {
            app.sync(false)
        }
        if app.setup {
            app.show()
        } else {
            app.fold()
        }
        APP.with(|a| *a.borrow_mut() = Some(app));
        WTSRegisterSessionNotification(h, 0);
        SetTimer(h, 1, 60000, None);
        InvalidateRect(h, null(), 0);
        let mut msg = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN && msg.wParam == 27 {
                SendMessageW(h, WM_CLOSE, 0, 0);
                continue;
            }

            if msg.message == WM_KEYDOWN && [9, 13, 32].contains(&msg.wParam) {
                let done = APP.with(|a| {
                    let mut borrow = a.borrow_mut();
                    let Some(x) = borrow.as_mut() else {
                        return false;
                    };
                    if !x.setup || x.compact {
                        return false;
                    }
                    if msg.wParam == 9 {
                        x.setup_tab(GetKeyState(16) < 0);
                        return true;
                    }
                    if msg.lParam & (1 << 30) != 0 {
                        return msg.wParam == 13 || GetFocus() == h;
                    }
                    if GetFocus() == h {
                        if let Some(i) = x.keyboard {
                            x.setup_action(i);
                            return true;
                        }
                    }
                    if msg.wParam == 13 {
                        if GetFocus() == x.edits[2] {
                            x.setup_action(settings::SAVE)
                        } else {
                            x.setup_action(settings::CONNECT)
                        }
                        return true;
                    }
                    false
                });
                if done {
                    continue;
                }
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        DestroyWindow(h);
    }
}

#[cfg(test)]
#[test]
fn render_rings() {
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        let (dest, p) = bitmap(dc, 232);
        let old = SelectObject(dc, dest);
        PatBlt(dc, 0, 0, 232, 232, BLACKNESS);
        let src = CreateCompatibleDC(null_mut());
        for (i, v) in [56, 58, 100, 99].into_iter().enumerate() {
            let img = icon(Some(v), i % 2 == 1, 88, false);
            assert!(!img.is_null());
            let before = SelectObject(src, img);
            BitBlt(
                dc,
                18 + 108 * (i % 2) as i32,
                16 + 112 * (i / 2) as i32,
                88,
                88,
                src,
                0,
                0,
                SRCCOPY,
            );
            SelectObject(src, before);
            DeleteObject(img);
        }
        GdiFlush();
        let pixels = std::slice::from_raw_parts(p, 232 * 232);
        assert!(pixels[60 * 232 + 101] & 255 > 190);
        assert!((pixels[60 * 232 + 209] >> 8) & 255 > 180);
        if std::env::var_os("RENDER_SAMPLE").is_some() {
            std::fs::write(
                "target/sample.bgr",
                std::slice::from_raw_parts(p.cast::<u8>(), 232 * 232 * 4),
            )
            .unwrap();
        }
        SelectObject(dc, old);
        DeleteObject(dest);
        DeleteDC(dc);
        DeleteDC(src);
    }
}

#[test]
fn movement() {
    assert!(!dragging(false, 1, -2));
    assert!(dragging(false, -4, 0));
    assert!(dragging(true, 0, 0));
    let r = RECT {
        left: -1920,
        top: 0,
        right: 0,
        bottom: 1040,
    };
    let p = constrain(r, POINT { x: 200, y: 1200 }, 116, 60);
    assert_eq!((p.x, p.y), (-116, 980));
    let p = constrain(r, POINT { x: -1950, y: -200 }, 416, 558);
    assert_eq!((p.x, p.y), (-1920, 0));
}

#[test]
fn test_resize() {
    for d in [96, 120, 144, 192] {
        let (b, h) = dims(DEFAULT_W, d);
        for x in -1..=1 {
            for y in -1..=1 {
                let g = Grip::at((x + 1) * (b - 1) / 2, (y + 1) * (h - 1) / 2, DEFAULT_W, d);
                assert_eq!((g.0, g.1), (x, y));
                if (x, y) == (0, 0) {
                    continue;
                }
                let (p, width) = g.adjust(POINT { x: 400, y: 300 }, DEFAULT_W, x * 30, y * 15, d);
                let (nb, nh) = dims(width, d);
                assert!(width > DEFAULT_W);
                assert!(((p.x - 400) * 2 + (nb - b) * (1 - x)).abs() <= 1);
                assert!(((p.y - 300) * 2 + (nh - h) * (1 - y)).abs() <= 1);
                assert_eq!(g.adjust(p, width, x * 1000, y * 1000, d).1, MAX_W);
                assert_eq!(g.adjust(p, width, -x * 1000, -y * 1000, d).1, MIN_W);
            }
        }
    }
}
#[test]
fn corners() {
    let mut p = vec![0u32; 92 * 48];
    round_surface(&mut p, 92, 48, 0);
    assert_eq!(p[0], 0);
    assert_eq!(p[46], 0xff000000);
    assert!(p.iter().filter(|&&v| v > 0 && v < 0xff000000).count() > 32);
    assert!(p.iter().eq(p.iter().rev()));
}
#[test]
fn layered_surface() {
    unsafe {
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW,
            w("STATIC").as_ptr(),
            null(),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        assert!(!h.is_null());
        let mut a = App::new(h);
        a.data = demo();
        a.demo = true;
        a.c.swap = false;
        a.transparency = 50;
        a.anchor = POINT { x: 100, y: 100 };
        for (width, d) in [(72, 96), (92, 96), (92, 144), (184, 96), (276, 144)] {
            a.width = width;
            a.scale = d;
            a.floating();
            let mut rect = zeroed();
            GetWindowRect(h, &mut rect);
            assert_eq!(
                (rect.right - rect.left, rect.bottom - rect.top),
                dims(width, d)
            );
        }
        a.width = 184;
        a.scale = 96;
        a.failed = true;
        a.floating();
        a.transparency = 100;
        a.floating();
        DestroyWindow(h);
        DeleteObject(a.editfont);
    }
}

#[test]
fn refresh_period() {
    assert_eq!(ms(DEFAULT_MINUTES), 300_000);
    for s in ["", "0", "-1", "1.1", "1441", "abc"] {
        assert_eq!(minutes(s), None)
    }
    assert_eq!(minutes(" 1 "), Some(1));
    assert_eq!(minutes("1440").map(ms), Some(86_400_000));
}
