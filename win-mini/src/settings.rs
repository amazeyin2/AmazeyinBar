use super::*;
use std::cell::Cell;

pub const HINT: &str = "连接信息仅在本机加密保存";
const FACE: &str = "Microsoft YaHei UI";
type Box4 = (i32, i32, i32, i32);
const FIELDS: [Box4; 3] = [(24, 116, 368, 40), (24, 224, 368, 40), (24, 452, 248, 40)];
const BUTTONS: [Box4; 6] = [
    (288, 16, 60, 36),
    (356, 16, 36, 36),
    (24, 308, 160, 40),
    (196, 308, 92, 40),
    (300, 308, 92, 40),
    (284, 452, 108, 40),
];
pub const BACK: usize = 0;
pub const CLOSE: usize = 1;
pub const CONNECT: usize = 2;
pub const DEMO: usize = 3;
pub const CLEAR: usize = 4;
pub const SAVE: usize = 5;
const ORDER: [usize; 9] = [6, 7, CONNECT, DEMO, CLEAR, 8, SAVE, BACK, CLOSE];
thread_local! {pub static DARK:Cell<bool>=const{Cell::new(false)};}
pub fn theme(dark: bool) -> (u32, u32) {
    if dark {
        (0x25282d, 0xf2f4f7)
    } else {
        (0xffffff, 0x19212d)
    }
}
pub unsafe fn edit_brush(dc: HDC) -> isize {
    let (bg, fg) = theme(DARK.get());
    SetTextColor(dc, rgb(fg));
    SetBkColor(dc, rgb(bg));
    SetDCBrushColor(dc, rgb(bg));
    GetStockObject(DC_BRUSH) as isize
}
pub fn field(i: usize, d: i32) -> (i32, i32, i32, i32) {
    let (x, y, b, h) = FIELDS[i];
    let height = dpi(20, d);
    (
        dpi(x + 12, d),
        dpi(y + h / 2, d) - height / 2,
        dpi(b - if i == 2 { 72 } else { 24 }, d),
        height,
    )
}
pub fn hit(x: i32, y: i32) -> Option<usize> {
    BUTTONS
        .iter()
        .chain(FIELDS.iter())
        .position(|&(l, t, w, h)| x >= l && x < l + w && y >= t && y < t + h)
}
fn blend(a: u32, b: u32, f: f32) -> u32 {
    let n = (f.clamp(0., 1.) * 256.) as u32;
    [0, 8, 16].into_iter().fold(0, |r, i| {
        r | (((((a >> i) & 255) * (256 - n) + ((b >> i) & 255) * n) >> 8) << i)
    })
}
unsafe fn fill(dc: HDC, r: RECT, c: u32) {
    let brush = GetStockObject(DC_BRUSH);
    SetDCBrushColor(dc, rgb(c));
    FillRect(dc, &r, brush);
}
// Antialias just the corners, keeping the middle on the GDI fast path.
pub(super) unsafe fn rounded(dc: HDC, r: RECT, radius: i32, bg: u32, fg: u32) {
    fill(
        dc,
        RECT {
            left: r.left + radius,
            right: r.right - radius,
            ..r
        },
        fg,
    );
    fill(
        dc,
        RECT {
            top: r.top + radius,
            bottom: r.bottom - radius,
            ..r
        },
        fg,
    );
    for y in 0..radius {
        for x in 0..radius {
            let edge =
                radius as f32 + 0.5 - ((radius - x) as f32 - 0.5).hypot((radius - y) as f32 - 0.5);
            if edge <= 0. {
                continue;
            }
            let color = rgb(blend(bg, fg, edge));
            for xx in [r.left + x, r.right - 1 - x] {
                for yy in [r.top + y, r.bottom - 1 - y] {
                    SetPixelV(dc, xx, yy, color);
                }
            }
        }
    }
}
unsafe fn mark(dc: HDC, d: i32, bg: u32) {
    let n = dpi(20, d);
    for (x, c, portion) in [(24, 0x2289e5, 0.74), (48, 0x14ae77, 0.58)] {
        let radius = n as f32 * 0.41;
        let thick = n as f32 * 0.088;
        let angle = std::f32::consts::TAU * portion;
        let (sx, sy) = angle.sin_cos();
        for y in 0..n {
            for i in 0..n {
                let a = i as f32 + 0.5 - n as f32 * 0.5;
                let b = n as f32 * 0.5 - y as f32 - 0.5;
                let dist = (a.hypot(b) - radius).abs();
                let end = a
                    .hypot(b - radius)
                    .min((a - sx * radius).hypot(b - sy * radius));
                let alpha = thick + 0.5 - dist;
                if alpha <= 0. {
                    continue;
                }
                let active = if a.atan2(b).rem_euclid(std::f32::consts::TAU) <= angle {
                    1.
                } else {
                    thick + 0.5 - end
                };
                SetPixelV(
                    dc,
                    dpi(x, d) + i,
                    dpi(24, d) + y,
                    rgb(blend(
                        bg,
                        blend(bg, c, 0.22 + 0.78 * active.clamp(0., 1.)),
                        alpha,
                    )),
                );
            }
        }
    }
}
impl App {
    pub unsafe fn setup_tab(&mut self, back: bool) {
        let pos = if GetFocus() == self.h {
            self.keyboard
        } else {
            self.edits
                .iter()
                .position(|e| *e == GetFocus())
                .map(|i| i + 6)
        };
        let j = pos
            .and_then(|v| ORDER.iter().position(|x| *x == v))
            .map_or(if back { 8 } else { 0 }, |i| {
                (i + if back { 8 } else { 1 }) % 9
            });
        self.setup_focus(ORDER[j]);
    }
    pub unsafe fn setup_focus(&mut self, i: usize) {
        self.keyboard = (i < 6).then_some(i);
        SetFocus(if i < 6 { self.h } else { self.edits[i - 6] });
        self.update();
    }

    pub fn panel_height(&self) -> i32 {
        if self.setup {
            558
        } else {
            164 + 132 * self.data.rows.len().clamp(1, 3) as i32
        }
    }
    fn detail_buttons(&self) -> [Box4; 6] {
        let y = self.panel_height() - 48;
        [
            (232, 16, 56, 36),
            (292, 16, 56, 36),
            BUTTONS[CLOSE],
            (176, y, 68, 36),
            (248, y, 68, 36),
            (336, y, 56, 36),
        ]
    }
    fn enabled(&self, i: usize) -> bool {
        match i {
            0 => !self.demo && self.worker.is_none(),
            3 => self.offset > 0,
            4 => self.offset + 3 < self.data.rows.len(),
            _ => true,
        }
    }
    pub fn detail_hit(&self, x: i32, y: i32) -> Option<usize> {
        let n = self.data.rows.len();
        if n > 1 && (24..392).contains(&x) && y >= 104 && y < self.panel_height() - 60 {
            let k = ((y - 104) / 132) as usize;
            if self.offset + k < n {
                return Some(6 + k);
            }
        }
        self.detail_buttons()
            .iter()
            .enumerate()
            .position(|(i, &(l, t, w, h))| {
                self.enabled(i) && (l..l + w).contains(&x) && (t..t + h).contains(&y)
            })
    }
    pub unsafe fn panel_paint(&self, dc: HDC) {
        let s = |x| dpi(x, self.scale);
        let r = |(x, y, w, h): Box4| RECT {
            left: s(x),
            top: s(y),
            right: s(x + w),
            bottom: s(y + h),
        };
        let dark = self.dark;
        let (input, ink) = theme(dark);
        let (bg, sub, muted, line, edge, brand, hover, red) = if dark {
            (
                0x191b20, 0xc3cad4, 0xa1aab8, 0x34383f, 0x505660, 0x81bcff, 0x30343c, 0xff9f96,
            )
        } else {
            (
                0xf8f9fb, 0x394455, 0x586579, 0xe0e4ea, 0xcbd2dc, 0x0b60bb, 0xe9edf3, 0xa23530,
            )
        };
        let fonts = [
            font(s(13), false, FACE),
            font(s(14), false, FACE),
            font(s(15), true, FACE),
            font(s(20), true, FACE),
        ];
        let text = |p: Box4, t: &str, i: usize, c, align| {
            label(dc, r(p), t, fonts[i], c, align | DT_END_ELLIPSIS)
        };
        fill(dc, r((0, 0, 416, self.panel_height())), bg);
        mark(dc, self.scale, bg);

        if !self.setup {
            let h = self.panel_height();
            let n = self.data.rows.len();
            let orange = if dark { 0xffac60 } else { 0xb75106 };
            let green = if dark { 0x42d694 } else { 0x008557 };
            text((80, 16, 152, 36), "Codex 额度", 3, ink, 0);
            text(
                (24, 64, 368, 28),
                &self.status,
                0,
                if self.failed { orange } else { muted },
                0,
            );
            fill(dc, r((24, 100, 368, 1)), line);
            if n == 0 {
                text(
                    (24, 144, 368, 36),
                    if self.worker.is_some() {
                        "正在获取账号额度…"
                    } else {
                        "暂无额度数据，请检查连接设置"
                    },
                    1,
                    muted,
                    DT_CENTER,
                );
            }
            for (k, a) in self.data.rows.iter().skip(self.offset).take(3).enumerate() {
                let y = 104 + k as i32 * 132;
                let hot = self.hover == Some(6 + k);
                let selected = n > 1 && self.idx == self.offset + k;
                let surface = if hot { hover } else { bg };
                if hot {
                    rounded(dc, r((12, y, 392, 132)), s(8), bg, surface);
                }
                let time = if a.warn {
                    "上次额度 · 待更新".into()
                } else if let Some(t) = a.stamp {
                    if now() - t < 60 {
                        "刚刚更新".into()
                    } else {
                        format!("{}前更新", span(now() - t))
                    }
                } else {
                    "更新时间未知".into()
                };
                let dx = if selected { 44 } else { 0 };
                if selected {
                    text((24, y + 8, 40, 28), "当前", 0, brand, 0);
                }
                text((24 + dx, y + 8, 220 - dx, 28), &a.name, 2, ink, 0);
                text(
                    (244, y + 8, 148, 28),
                    &time,
                    0,
                    if a.warn { orange } else { muted },
                    DT_RIGHT,
                );
                for j in 0..2 {
                    if !a.show[j] {
                        continue;
                    }
                    let top = y
                        + 36
                        + if a.show == [true, true] {
                            j as i32 * 44
                        } else {
                            20
                        };
                    let color = if a.warn { orange } else { [brand, green][j] };
                    let value = a.display(j);
                    text((24, top, 56, 28), ["5 小时", "7 天"][j], 1, sub, 0);
                    text((84, top, 64, 28), &pct(value), 2, ink, DT_RIGHT);
                    text(
                        (152, top, 240, 28),
                        &a.windows[j].time(),
                        0,
                        muted,
                        DT_RIGHT,
                    );
                    let track = r((24, top + 30, 368, 6));
                    rounded(dc, track, s(3), surface, line);
                    let len = (track.right - track.left) * value.unwrap_or(0) as i32 / 100;
                    if len > 0 {
                        rounded(
                            dc,
                            RECT {
                                right: track.left + len,
                                ..track
                            },
                            s(3).min(len / 2),
                            line,
                            color,
                        );
                    }
                }
                if k > 0 {
                    fill(dc, r((24, y, 368, 1)), line);
                }
            }
            fill(dc, r((24, h - 60, 368, 1)), line);
            let tip = if n > 3 {
                format!("第 {} / {} 页", self.offset / 3 + 1, n.div_ceil(3))
            } else if n > 1 {
                "点击账号切换悬浮窗".into()
            } else {
                "关闭面板可返回悬浮窗".into()
            };
            text((24, h - 48, 152, 36), &tip, 0, muted, 0);
            for (i, p) in self.detail_buttons().into_iter().enumerate() {
                if n <= 3 && (i == 3 || i == 4) {
                    continue;
                }
                let active = self.enabled(i);
                if active && self.hover == Some(i) {
                    rounded(dc, r(p), s(8), bg, hover);
                }
                let fg = if !active {
                    blend(muted, bg, 0.46)
                } else if i == 0 {
                    brand
                } else {
                    sub
                };
                text(
                    p,
                    ["刷新", "设置", "×", "上一页", "下一页", "退出"][i],
                    if i == 2 { 3 } else { 1 },
                    fg,
                    DT_CENTER,
                );
            }
        } else {
            text((80, 16, 196, 36), "连接设置", 3, ink, 0);
            fill(dc, r((24, 68, 368, 1)), line);
            text((24, 84, 368, 24), "服务地址", 2, ink, 0);
            text(
                (24, 160, 368, 24),
                "受限密钥仅可连接 sub.amazeyin.com",
                0,
                muted,
                0,
            );
            text((24, 192, 368, 24), "受限密钥或查看码", 2, ink, 0);
            text(
                (24, 268, 368, 24),
                "使用 qb_ 查看码时，请填写配套的 HTTPS 服务地址。",
                0,
                muted,
                0,
            );
            let color = if self.status == HINT || self.status.starts_with("已") {
                muted
            } else {
                red
            };
            text((24, 356, 368, 24), &self.status, 0, color, 0);
            fill(dc, r((24, 396, 368, 1)), line);
            text((24, 416, 368, 24), "自动刷新间隔", 2, ink, 0);
            text(
                (24, 500, 368, 24),
                "范围为 1 至 1440 分钟，默认 5 分钟。可随时手动刷新。",
                0,
                muted,
                0,
            );
            let focus = GetFocus();
            for (i, &p) in FIELDS.iter().enumerate() {
                let focused = self.edits[i] == focus;
                let mut rect = r(p);
                rounded(dc, rect, s(8), bg, if focused { brand } else { edge });
                let k = if focused { s(2) } else { s(1) };
                InflateRect(&mut rect, -k, -k);
                rounded(
                    dc,
                    rect,
                    s(8) - k,
                    if focused { brand } else { edge },
                    input,
                );
            }
            text((212, 452, 48, 40), "分钟", 1, sub, DT_RIGHT);
            for (i, &p) in BUTTONS.iter().enumerate() {
                let hot = self.hover == Some(i);
                let focused = focus == self.h && self.keyboard == Some(i);
                let primary = i == CONNECT;
                let outlined = i == SAVE || i == DEMO;
                let mut rc = r(p);
                if focused {
                    let mut outer = rc;
                    InflateRect(&mut outer, s(4), s(4));
                    rounded(dc, outer, s(12), bg, brand);
                    InflateRect(&mut outer, -s(2), -s(2));
                    rounded(dc, outer, s(10), brand, bg);
                }
                let mut surface = if primary {
                    brand
                } else if outlined {
                    input
                } else {
                    bg
                };
                if hot {
                    surface = if primary {
                        blend(brand, ink, 0.14)
                    } else {
                        hover
                    }
                }
                if self.pressed == Some(i) && hot {
                    surface = blend(surface, ink, 0.10);
                }
                if outlined {
                    rounded(dc, rc, s(8), bg, edge);
                    InflateRect(&mut rc, -s(1), -s(1));
                }
                rounded(
                    dc,
                    rc,
                    if outlined { s(7) } else { s(8) },
                    if outlined { edge } else { bg },
                    surface,
                );
                let fg = if primary {
                    if dark {
                        0x0e2237
                    } else {
                        0xffffff
                    }
                } else if i == CLEAR {
                    red
                } else if i == SAVE {
                    brand
                } else {
                    sub
                };
                if i == CLOSE {
                    let pen = CreatePen(PS_SOLID, s(2), rgb(fg));
                    let old = SelectObject(dc, pen);
                    for d in [-1, 1] {
                        MoveToEx(dc, s(369), s(34 + 5 * d), null_mut());
                        LineTo(dc, s(379), s(34 - 5 * d));
                    }
                    SelectObject(dc, old);
                    DeleteObject(pen);
                } else {
                    text(
                        p,
                        ["返回", "", "验证并保存", "查看示例", "清除连接", "保存间隔"][i],
                        1,
                        fg,
                        DT_CENTER,
                    );
                }
            }
        }
        for f in fonts {
            DeleteObject(f);
        }
    }
}
#[test]
fn settings_bounds() {
    for (i, &(x, y, w, h)) in BUTTONS.iter().chain(FIELDS.iter()).enumerate() {
        assert_eq!(hit(x, y), Some(i));
        assert_eq!(hit(x + w - 1, y + h - 1), Some(i));
        assert_ne!(hit(x + w, y), Some(i));
    }
    assert_eq!(hit(292, 328), None);
    for d in [96, 120, 144, 192] {
        for (i, &(x, y, b, h)) in FIELDS.iter().enumerate() {
            let (l, t, width, height) = field(i, d);
            assert!(
                l > dpi(x, d)
                    && t > dpi(y, d)
                    && l + width < dpi(x + b, d)
                    && t + height < dpi(y + h, d)
            );
        }
    }
}

#[test]
fn settings_render() {
    unsafe {
        let class = w("MiniSettingsTest");
        let inst = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            hInstance: inst,
            lpfnWndProc: Some(proc),
            lpszClassName: class.as_ptr(),
            ..zeroed()
        };
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            null(),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            624,
            837,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        assert!(!h.is_null());
        let mut a = App::new(h);
        a.c = Config {
            host: HOST.into(),
            key: "*".repeat(96),
            ..Default::default()
        };
        a.interval = 5;
        a.compact = false;
        a.settings(true);
        assert_eq!(a.interval, 5);
        SetWindowPos(
            h,
            HWND_BOTTOM,
            -10000,
            -10000,
            624,
            837,
            SWP_SHOWWINDOW | SWP_NOACTIVATE,
        );
        a.setup_focus(CONNECT);
        assert_eq!(a.keyboard, Some(CONNECT));
        a.setup_tab(true);
        assert_eq!(a.keyboard, None);
        SetFocus(h);
        assert_eq!(edit_text(a.edits[2]), "5");
        for (dark, d) in [(false, 120), (true, 120), (false, 96), (true, 144)] {
            a.dark = dark;
            DARK.set(dark);
            a.locked = true;
            a.event(WM_DPICHANGED, d as _, 0);
            a.locked = false;
            let b = dpi(416, d);
            let height = dpi(558, d);
            let dc = CreateCompatibleDC(null_mut());
            let (img, p) = bitmap(dc, height);
            let old = SelectObject(dc, img);
            a.panel_paint(dc);
            for (i, e) in a.edits.iter().enumerate() {
                let (l, t, width, hgt) = field(i, d);
                let state = SaveDC(dc);
                SetViewportOrgEx(dc, l, t, null_mut());
                IntersectClipRect(dc, 0, 0, width, hgt);
                SendMessageW(*e, WM_PRINTCLIENT, dc as _, PRF_CLIENT as _);
                RestoreDC(dc, state);
            }
            GdiFlush();
            assert!(!p.is_null());
            if std::env::var_os("RENDER_SETTINGS").is_some() {
                let bytes =
                    std::slice::from_raw_parts(p.cast::<u8>(), (height * height * 4) as usize);
                let data: Vec<u8> = bytes
                    .chunks((height * 4) as usize)
                    .flat_map(|row| row[..(b * 4) as usize].iter().copied())
                    .collect();
                std::fs::write(format!("target/settings-{dark}-{b}-{height}.raw"), data).unwrap();
            }
            SelectObject(dc, old);
            DeleteObject(img);
            DeleteDC(dc);
        }

        a.setup = false;
        a.scale = 120;
        a.demo = false;
        a.failed = false;
        a.status = "分组 12   ·   1 个账号  ·  每 5 分钟同步".into();
        for (name, count, dark) in [
            ("single", 1, false),
            ("multi", 3, true),
            ("pages", 4, false),
        ] {
            a.dark = dark;
            a.data = demo();
            a.data.rows.extend(demo().rows);
            a.data.rows.truncate(count);
            if count > 1 {
                a.status = format!("示例分组   ·   {count} 个账号  ·  每 5 分钟同步");
                a.data.rows[2].warn = true;
            }
            assert_eq!(
                a.detail_hit(32, 120),
                if count > 1 { Some(6) } else { None }
            );
            assert_eq!(
                a.detail_hit(260, a.panel_height() - 36),
                if count > 3 { Some(4) } else { None }
            );
            let b = dpi(416, a.scale);
            let height = dpi(a.panel_height(), a.scale);
            let stride = b.max(height);
            let dc = CreateCompatibleDC(null_mut());
            let (img, p) = bitmap(dc, stride);
            let old = SelectObject(dc, img);
            a.panel_paint(dc);
            GdiFlush();
            if std::env::var_os("RENDER_SETTINGS").is_some() {
                let bytes =
                    std::slice::from_raw_parts(p.cast::<u8>(), (stride * height * 4) as usize);
                let data: Vec<_> = bytes
                    .chunks((stride * 4) as usize)
                    .flat_map(|row| row[..(b * 4) as usize].iter().copied())
                    .collect();
                std::fs::write(format!("target/settings-{name}-{b}-{height}.raw"), data).unwrap();
            }
            SelectObject(dc, old);
            DeleteObject(img);
            DeleteDC(dc);
        }

        a.compact = true;
        a.data = demo();
        a.idx = 0;
        a.anchor = POINT { x: 200, y: 200 };
        for (d, dark, warn) in [
            (96, false, false),
            (120, false, false),
            (144, true, false),
            (120, true, true),
        ] {
            a.scale = d;
            a.dark = dark;
            a.failed = warn;
            a.event(0x02a1, 0, 0);
            assert!(!a.tip.is_null());
            let mut rc = zeroed();
            GetWindowRect(a.tip, &mut rc);
            assert_eq!(rc.right - rc.left, dpi(340, d));
            assert!(rc.bottom <= a.anchor.y);
        }
        a.data.rows[0].show = [true, false];
        a.failed = false;
        a.show_tip();
        let mut rc = zeroed();
        GetWindowRect(a.tip, &mut rc);
        assert_eq!(rc.bottom - rc.top, dpi(48, a.scale));
        a.event(0x02a3, 0, 0);
        assert!(a.tip.is_null());
        DestroyWindow(h);
        DeleteObject(a.editfont);
    }
}
