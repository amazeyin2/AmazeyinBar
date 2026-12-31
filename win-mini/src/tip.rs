use super::*;
use windows_sys::Win32::System::Time::*;

fn local_time(epoch: i64) -> Option<String> {
    let ticks = u64::try_from(epoch.checked_add(11644473600)?)
        .ok()?
        .checked_mul(10_000_000)?;
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    unsafe {
        let mut utc = zeroed();
        let mut t: SYSTEMTIME = zeroed();
        if FileTimeToSystemTime(&ft, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(null(), &utc, &mut t) == 0
        {
            return None;
        }
        Some(format!(
            "{:02}/{:02} {:02}:{:02}",
            t.wMonth, t.wDay, t.wHour, t.wMinute
        ))
    }
}

struct Reset {
    index: usize,
    at: String,
    remaining: String,
}
impl App {
    fn resets(&self) -> (bool, Vec<Reset>) {
        let Some(row) = self.data.rows.get(self.idx) else {
            return (false, vec![]);
        };
        let mut lines = vec![];
        let current = now();
        for j in if self.c.swap { [1, 0] } else { [0, 1] } {
            if !row.show[j] {
                continue;
            }
            let win = row.windows[j];
            let mut at = win.time();
            let mut remaining = String::new();
            if let Some(end) = win.end.filter(|&e| e > current && win.pct.is_some()) {
                if let Some(t) = local_time(end) {
                    at = format!("{t} 重置");
                    remaining = if end - current < 60 {
                        "不到 1 分钟后".into()
                    } else {
                        format!("{}后", span(end - current))
                    };
                }
            }
            lines.push(Reset {
                index: j,
                at,
                remaining,
            });
        }
        (self.failed || row.warn, lines)
    }
    pub unsafe fn hide_tip(&mut self) {
        if !self.tip.is_null() {
            DestroyWindow(self.tip);
            self.tip = null_mut();
        }
    }
    pub unsafe fn show_tip(&mut self) {
        if !self.compact || self.locked || self.drag.is_some() {
            return;
        }
        let (warn, lines) = self.resets();
        let s = |n| dpi(n, self.scale);
        let width = s(if lines.is_empty() { 160 } else { 340 });
        let height = s(16 + 32 * lines.len().max(1) as i32 + if warn { 24 } else { 0 });
        let work = area(self.anchor);
        let gap = s(8);
        let (b, h) = dims(self.width, self.scale);
        let mut p = POINT {
            x: self.anchor.x + (b - width) / 2,
            y: self.anchor.y - height - gap,
        };
        if p.y < work.top {
            p.y = self.anchor.y + h + gap
        }
        p = constrain(work, p, width, height);
        if self.tip.is_null() {
            self.tip = CreateWindowExW(
                WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TRANSPARENT
                    | WS_EX_LAYERED,
                w("STATIC").as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                self.h,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            if self.tip.is_null() {
                return;
            }
        }
        let dc = CreateCompatibleDC(null_mut());
        let (img, bits) = bitmap(dc, width);
        if bits.is_null() {
            DeleteObject(img);
            DeleteDC(dc);
            self.hide_tip();
            return;
        }
        let old = SelectObject(dc, img);
        let (bg, ink, muted, edge, blue, green, orange) = if self.dark {
            (
                0x25282d, 0xf2f4f7, 0xbac3cf, 0x454a52, 0x81bcff, 0x42d694, 0xffac60,
            )
        } else {
            (
                0xf8f9fb, 0x19212d, 0x536175, 0xd9dfe7, 0x0b70cd, 0x008557, 0xb75106,
            )
        };
        let face = "Microsoft YaHei UI";
        let regular = font(s(13), false, face);
        let strong = font(s(14), true, face);
        let rect = |x, y, b, h| RECT {
            left: s(x),
            top: s(y),
            right: s(x + b),
            bottom: s(y + h),
        };
        let brush = CreateSolidBrush(rgb(bg));
        FillRect(
            dc,
            &RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            },
            brush,
        );
        DeleteObject(brush);
        if lines.is_empty() {
            label(
                dc,
                rect(0, 8, 160, 32),
                "暂无额度数据",
                regular,
                muted,
                DT_CENTER,
            );
        }
        if warn {
            label(
                dc,
                rect(16, 8, 308, 24),
                "刷新失败，显示上次记录",
                regular,
                orange,
                0,
            );
        }
        for (i, line) in lines.iter().enumerate() {
            let y = 8 + 32 * i as i32 + if warn { 24 } else { 0 };
            let color = if warn {
                orange
            } else {
                [blue, green][line.index]
            };
            settings::rounded(dc, rect(16, y + 12, 8, 8), s(4), bg, color);
            label(
                dc,
                rect(32, y, 48, 32),
                ["5 小时", "7 天"][line.index],
                regular,
                ink,
                0,
            );
            label(dc, rect(88, y, 132, 32), &line.at, strong, ink, 0);
            label(
                dc,
                rect(220, y, 104, 32),
                &line.remaining,
                regular,
                muted,
                DT_RIGHT,
            );
        }
        DeleteObject(regular);
        DeleteObject(strong);
        GdiFlush();
        // Feather the outer edge and composite a one-pixel border in premultiplied BGRA.
        let pixels = std::slice::from_raw_parts_mut(bits, (width * height) as usize);
        let radius = s(12) as f32;
        for (i, px) in pixels.iter_mut().enumerate() {
            let x = i as i32 % width;
            let y = i as i32 / width;
            let dx = x.min(width - 1 - x) as f32 + 0.5;
            let dy = y.min(height - 1 - y) as f32 + 0.5;
            let dist = if dx < radius && dy < radius {
                radius - (radius - dx).hypot(radius - dy)
            } else {
                dx.min(dy)
            };
            if dist >= 1.5 {
                *px |= 0xff000000;
                continue;
            }
            let alpha = (255. * (dist + 0.5).clamp(0., 1.)).round() as u32;
            *px = (alpha << 24)
                | ((((edge >> 16) & 255) * alpha / 255) << 16)
                | ((((edge >> 8) & 255) * alpha / 255) << 8)
                | ((edge & 255) * alpha / 255);
        }
        #[cfg(test)]
        if std::env::var_os("RENDER_SETTINGS").is_some() {
            let name = if warn {
                "cached"
            } else if self.dark {
                "night"
            } else {
                "day"
            };
            std::fs::write(
                format!("target/settings-{name}-{width}-{height}.raw"),
                std::slice::from_raw_parts(bits.cast::<u8>(), pixels.len() * 4),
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
            self.tip,
            null_mut(),
            &p,
            &SIZE {
                cx: width,
                cy: height,
            },
            dc,
            &POINT { x: 0, y: 0 },
            0,
            &blend,
            ULW_ALPHA,
        );
        SelectObject(dc, old);
        DeleteObject(img);
        DeleteDC(dc);
        if ok != 0 {
            ShowWindow(self.tip, SW_SHOWNOACTIVATE);
        } else {
            self.hide_tip();
        }
    }
}
