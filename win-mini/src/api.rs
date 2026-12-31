use super::*;
use serde_json::{json, Value as V};
use std::{collections::HashSet, ffi::c_void, fs, path::PathBuf};
use windows_sys::Win32::{
    Networking::WinHttp::*, Security::Cryptography::*, Storage::FileSystem::*,
};

pub const HOST: &str = "https://sub.amazeyin.com";
pub type R<T> = Result<T, &'static str>;
#[derive(Clone, Default)]
pub struct Config {
    pub host: String,
    pub key: String,
    pub pick: String,
    pub swap: bool,
    pub cache: V,
}
fn dir() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("AmazeyinQuota")
}
fn protect(buf: &[u8], encode: bool) -> R<Vec<u8>> {
    unsafe {
        let blob = CRYPT_INTEGER_BLOB {
            cbData: buf.len() as _,
            pbData: buf.as_ptr() as _,
        };
        let mut out = zeroed();
        let ok = if encode {
            CryptProtectData(&blob, null(), null(), null_mut(), null(), 1, &mut out)
        } else {
            CryptUnprotectData(&blob, null_mut(), null(), null_mut(), null(), 1, &mut out)
        };
        if ok == 0 {
            return Err("Windows 无法处理本机配置");
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        std::ptr::write_bytes(out.pbData, 0, out.cbData as _);
        LocalFree(out.pbData as _);
        Ok(bytes)
    }
}
fn unpack(data: &[u8]) -> Option<Config> {
    let v: V = serde_json::from_slice(&protect(data, false).ok()?).ok()?;
    Some(Config {
        host: v[0].as_str()?.into(),
        key: v[1].as_str()?.into(),
        pick: v[2].as_str()?.into(),
        swap: v[3] == "swap",
        cache: v[4].clone(),
    })
}
pub fn load() -> Config {
    let path = dir().join("rust.dat");
    let f = if path.exists() {
        path
    } else {
        dir().join("direct.dat")
    };
    fs::read(f)
        .ok()
        .and_then(|b| unpack(&b))
        .unwrap_or_else(|| Config {
            host: HOST.into(),
            ..Default::default()
        })
}
pub fn save(c: &Config) -> R<()> {
    let buffer = protect(
        json!([
            c.host,
            c.key,
            c.pick,
            if c.swap { "swap" } else { "rings" },
            c.cache
        ])
        .to_string()
        .as_bytes(),
        true,
    )?;
    let d = dir();
    if fs::read(d.join("rust.dat"))
        .ok()
        .and_then(|v| unpack(&v))
        .is_some_and(|a| {
            a.host == c.host
                && a.key == c.key
                && a.pick == c.pick
                && a.swap == c.swap
                && a.cache == c.cache
        })
    {
        return Ok(());
    }
    let t = d.join("rust.tmp");
    let f = d.join("rust.dat");
    fs::create_dir_all(d)
        .and_then(|_| fs::write(&t, buffer))
        .map_err(|_| "无法写入配置")?;
    if unsafe {
        MoveFileExW(
            w(&t.to_string_lossy()).as_ptr(),
            w(&f.to_string_lossy()).as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        return Err("无法保存配置");
    }
    Ok(())
}
pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as _
}
fn date(v: &V) -> Option<i64> {
    Some(
        chrono::DateTime::parse_from_rfc3339(v.as_str()?)
            .ok()?
            .timestamp(),
    )
}
pub fn span(t: i64) -> String {
    let m = t.max(0) / 60;
    if m >= 1440 {
        format!("{} 天 {} 小时", m / 1440, m / 60 % 24)
    } else if m >= 60 {
        format!("{} 小时 {} 分", m / 60, m % 60)
    } else {
        format!("{} 分", m)
    }
}
#[derive(Clone, Copy, Default)]
pub struct Window {
    pub pct: Option<u8>,
    pub end: Option<i64>,
}
impl Window {
    pub fn left(self) -> Option<u8> {
        self.pct.filter(|_| self.end.is_none_or(|e| e > now()))
    }
    pub fn time(self) -> String {
        match (self.end, self.pct) {
            (_, None) => "暂无数据".into(),
            (Some(e), _) if e <= now() => "等待刷新".into(),
            (Some(e), _) => format!("{}后重置", span(e - now())),
            _ => "重置时间未知".into(),
        }
    }
}
fn window(v: &V, relay: bool) -> Window {
    let used = v[if relay { "used" } else { "utilization" }]
        .as_f64()
        .filter(|x| *x >= 0. && v["utilization_unknown"] != true);
    Window {
        pct: used.map(|x| (100. - x.min(100.)).round() as u8),
        end: date(&v[if relay { "reset" } else { "resets_at" }]),
    }
}
pub struct Row {
    pub name: String,
    pub windows: [Window; 2],
    pub show: [bool; 2],
    pub stamp: Option<i64>,
    pub warn: bool,
}
pub struct Data {
    pub rows: Vec<Row>,
    pub group: Option<u64>,
}
pub fn demo() -> Data {
    Data {
        group: None,
        rows: [
            ("Studio · Pro", 56, 58),
            ("Lab · Plus", 100, 99),
            ("Design", 13, 74),
        ]
        .into_iter()
        .map(|(n, a, b)| Row {
            name: n.into(),
            windows: [
                Window {
                    pct: Some(a),
                    end: Some(now() + 8200),
                },
                Window {
                    pct: Some(b),
                    end: Some(now() + 277200),
                },
            ],
            show: [true, true],
            stamp: Some(now()),
            warn: false,
        })
        .collect(),
    }
}
struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn handle(p: *mut c_void) -> R<Handle> {
    if p.is_null() {
        Err("无法连接服务")
    } else {
        Ok(Handle(p))
    }
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit())
}
pub fn validate(c: &Config) -> R<bool> {
    if let Some((id, key)) = c
        .key
        .strip_prefix("adm_sc_")
        .and_then(|s| s.split_once('_'))
    {
        if c.host.trim_end_matches('/') != HOST {
            return Err("受限密钥只允许连接 sub.amazeyin.com");
        }
        if hex(id, 24) && hex(key, 64) {
            return Ok(false);
        }
    }
    if c.key.strip_prefix("qb_").is_some_and(|s| hex(s, 64)) {
        let h = c
            .host
            .trim_end_matches('/')
            .strip_prefix("https://")
            .ok_or("请输入 HTTPS 根地址")?;
        let (host, port) = h.split_once(':').unwrap_or((h, "443"));
        if !host.is_empty()
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
            && port.parse::<u16>().unwrap_or(0) > 0
        {
            return Ok(true);
        }
        return Err("查看码需要有效的 HTTPS 根地址");
    }
    Err("请填写有效的 adm_sc_ 受限密钥或 qb_ 查看码")
}
pub fn fetch(c: &Config, force: bool) -> R<Data> {
    unsafe {
        let relay = validate(c)?;
        let h = c.host.trim_end_matches('/').trim_start_matches("https://");
        let (host, port) = h.split_once(':').unwrap_or((h, "443"));
        let ses = handle(WinHttpOpen(
            w("AmazeyinBar/1").as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        WinHttpSetTimeouts(ses.0, 5000, 7000, 12000, 25000);
        let con = handle(WinHttpConnect(
            ses.0,
            w(host).as_ptr(),
            port.parse().map_err(|_| "端口无效")?,
            0,
        ))?;
        query(relay, force, |path, body| {
            let req = handle(WinHttpOpenRequest(
                con.0,
                w(if body.is_empty() { "GET" } else { "POST" }).as_ptr(),
                w(path).as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            ))?;
            let policy: u32 = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
            if WinHttpSetOption(
                req.0,
                WINHTTP_OPTION_REDIRECT_POLICY,
                &policy as *const _ as _,
                4,
            ) == 0
            {
                return Err("无法禁用重定向");
            }
            let header = w(&if relay {
                format!("Authorization: Bearer {}\r\n", c.key)
            } else {
                format!("x-api-key: {}\r\nContent-Type: application/json\r\n", c.key)
            });
            let n = body.len() as u32;
            if WinHttpSendRequest(
                req.0,
                header.as_ptr(),
                u32::MAX,
                if n == 0 {
                    null_mut()
                } else {
                    body.as_ptr() as _
                },
                n,
                n,
                0,
            ) == 0
                || WinHttpReceiveResponse(req.0, null_mut()) == 0
            {
                return Err("网络或 TLS 连接失败，请检查地址");
            }
            let mut code = 0u32;
            let mut size = 4;
            if WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                &mut code as *mut _ as _,
                &mut size,
                null_mut(),
            ) == 0
            {
                return Err("响应无效");
            }
            match code {
                200 => {}
                401 => return Err("401 · 请检查密钥和有效期"),
                403 | 404 => {
                    return Err(if relay {
                        "查看码未授权"
                    } else if n == 0 {
                        "请检查 accounts.read"
                    } else {
                        "请检查 accounts.usage.read"
                    })
                }
                429 => return Err("请求过于频繁，请稍后再试"),
                _ => return Err("服务返回错误，请检查地址"),
            }
            let mut buf = [0u8; 16384];
            let mut bytes = vec![];
            loop {
                let mut count = 0;
                if WinHttpReadData(req.0, buf.as_mut_ptr() as _, buf.len() as _, &mut count) == 0 {
                    return Err("读取响应失败");
                }
                if count == 0 {
                    break;
                }
                bytes.extend_from_slice(&buf[..count as usize]);
                if bytes.len() > 8_388_608 {
                    return Err("响应超出限制");
                }
            }
            let mut v: V = serde_json::from_slice(&bytes).map_err(|_| "响应格式无效")?;
            if relay {
                Ok(v)
            } else if v["code"] == 0 {
                Ok(v["data"].take())
            } else {
                Err("服务未返回有效数据")
            }
        })
    }
}

fn query(relay: bool, force: bool, mut send: impl FnMut(&str, &str) -> R<V>) -> R<Data> {
    let mut rows = Vec::new();
    let mut group = None;
    if relay {
        let v = send("/quota", "")?;
        for a in v.as_array().ok_or("查看码响应无效")? {
            let show = match a["scope"].as_str() {
                Some("both") => [true, true],
                Some("5h") => [true, false],
                Some("7d") => [false, true],
                _ => return Err("未知授权范围"),
            };
            let mut windows = [window(&a["short"], true), window(&a["week"], true)];
            for i in 0..2 {
                if !show[i] {
                    windows[i] = Window::default()
                }
            }
            rows.push(Row {
                name: a["name"].as_str().unwrap_or("账号").into(),
                show,
                windows,
                stamp: date(&a["updated"]),
                warn: a["warning"] == true,
            })
        }
    } else {
        let mut acc = vec![];
        let mut seen = HashSet::new();
        for page in 1..=1000 {
            let d = send(
                &format!(
                    "/api/v1/admin/accounts?page={page}&page_size=100&platform=openai&type=oauth"
                ),
                "",
            )?;
            let items = d["items"].as_array().ok_or("列表格式错误")?;
            for a in items {
                if a["platform"] != "openai" || a["type"] != "oauth" {
                    continue;
                }
                let g = a["group_ids"]
                    .as_array()
                    .filter(|x| x.len() == 1)
                    .and_then(|x| x[0].as_u64())
                    .filter(|&x| x > 0)
                    .ok_or("请仅授权一个分组")?;
                if group.replace(g).is_some_and(|old| old != g) {
                    return Err("检测到多个分组，已停止查询");
                }
                let id = a["id"]
                    .as_u64()
                    .filter(|&x| x > 0 && seen.insert(x))
                    .ok_or("列表发生变化，请刷新")?;
                acc.push((
                    id,
                    format!("{} · {id}", a["name"].as_str().unwrap_or("账号")),
                ))
            }
            if page * 100 >= d["total"].as_u64().ok_or("列表缺少总数")? {
                break;
            }
            if items.is_empty() || page == 1000 {
                return Err("分页异常");
            }
        }
        for batch in acc.chunks(100) {
            let ids: Vec<_> = batch.iter().map(|a| a.0).collect();
            let d = send(
                "/api/v1/admin/accounts/usage/batch",
                &json!({"account_ids":ids,"force":force}).to_string(),
            )?;
            let usage = d["usage"].as_object().ok_or("额度响应无效")?;
            for (id, name) in batch {
                let u = usage.get(&id.to_string()).unwrap_or(&V::Null);
                let windows = [
                    window(&u["five_hour"], false),
                    window(&u["seven_day"], false),
                ];
                let warn = windows.iter().all(|x| x.pct.is_none())
                    || ["error", "error_code"]
                        .iter()
                        .any(|k| u[*k].as_str().is_some_and(|s| !s.is_empty()));
                rows.push(Row {
                    name: name.clone(),
                    show: [true, true],
                    windows,
                    stamp: date(&u["updated_at"]),
                    warn,
                })
            }
        }
    }
    if rows.is_empty() {
        return Err("未找到授权账号");
    }
    Ok(Data { rows, group })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dpapi() {
        let b = protect(br#"["domain","example","name","swap"]"#, true).unwrap();
        assert!(unpack(&b).unwrap().swap)
    }
    #[test]
    fn scopes() {
        let a = query(true, false, |_, _| {
            Ok(json!([{"name":"a","scope":"7d","short":{"used":4},"week":{"used":12.9}}]))
        })
        .unwrap();
        assert_eq!(a.rows[0].windows.map(Window::left), [None, Some(87)])
    }
    #[test]
    fn groups() {
        assert!(query(false,false,|_,body|{assert!(body.is_empty());Ok(json!({"items":[{"id":1,"group_ids":[1],"type":"oauth","platform":"openai"},{"id":2,"group_ids":[2],"type":"oauth","platform":"openai"}],"total":2}))}).is_err())
    }
    #[test]
    fn batch() {
        let mut n = 0;
        let a=query(false,true,|_,b|{n+=1;if n<=2{let items:Vec<_>=(if n==1{1..101}else{101..102}).map(|id|json!({"platform":"openai","type":"oauth","id":id,"group_ids":[11]})).collect();Ok(json!({"items":items,"total":101}))}else{let req:V=serde_json::from_str(b).unwrap();assert_eq!(req["force"],true);assert_eq!(req["account_ids"].as_array().unwrap().len(),if n==3{100}else{1});Ok(json!({"usage":{"1":{"five_hour":{"utilization":44},"seven_day":{"utilization":1,"resets_at":"2021-01-01T00:00:00Z"}}}}))}}).unwrap();
        assert_eq!(n, 4);
        assert_eq!(a.rows[0].windows.map(Window::left), [Some(56), None]);
        assert!(a.rows[100].warn)
    }
}

// Stored under DPAPI with the exact connection, never in the position file.
impl Row {
    pub fn display(&self, j: usize) -> Option<u8> {
        if !self.show[j] {
            return None;
        }
        if self.warn {
            self.windows[j].pct
        } else {
            self.windows[j].left()
        }
    }
}
impl Data {
    pub fn remember(&mut self, c: &mut Config) {
        let old = c.restore();
        let by_name: std::collections::HashMap<_, _> =
            old.rows.iter().map(|r| (r.name.as_str(), r)).collect();
        let mut saved = vec![];
        for a in &mut self.rows {
            let prior = by_name
                .get(a.name.as_str())
                .filter(|_| self.group == old.group);
            let mut good = false;
            for j in 0..2 {
                if !a.show[j] {
                    a.windows[j] = Window::default();
                    continue;
                }
                if a.windows[j].left().is_some() {
                    good = true
                }
            }
            if !good {
                a.warn = true;
            }
            if let Some(last) = prior {
                let failed = a.warn;
                for j in 0..2 {
                    if a.show[j]
                        && last.show[j]
                        && last.windows[j].pct.is_some()
                        && (failed || a.windows[j].left().is_none())
                    {
                        a.windows[j] = last.windows[j];
                        a.warn = true;
                    }
                }
                if failed {
                    a.stamp = last.stamp
                }
            }
            let values = a.windows.map(|win| json!([win.pct, win.end]));
            saved.push(json!([a.name, a.show, values, a.stamp]));
        }
        c.cache = json!([self.group, saved]);
    }
}
impl Config {
    pub fn restore(&self) -> Data {
        let mut rows = vec![];
        if let Some(items) = self.cache[1].as_array() {
            for a in items {
                let Some(name) = a[0].as_str() else { continue };
                let show = [a[1][0] == true, a[1][1] == true];
                let windows = [0usize, 1].map(|i| {
                    if show[i] {
                        Window {
                            pct: a[2][i][0].as_u64().filter(|v| *v <= 100).map(|x| x as u8),
                            end: a[2][i][1].as_i64(),
                        }
                    } else {
                        Window::default()
                    }
                });
                rows.push(Row {
                    name: name.into(),
                    show,
                    windows,
                    stamp: a[3].as_i64(),
                    warn: true,
                });
            }
        }
        Data {
            group: self.cache[0].as_u64(),
            rows,
        }
    }
    pub fn fallback(&mut self, e: &str) -> Data {
        // A denial or scope change must not restore formerly authorized rows.
        if matches!(
            e,
            "401 · 请检查密钥和有效期"
                | "查看码未授权"
                | "请检查 accounts.read"
                | "请检查 accounts.usage.read"
                | "未知授权范围"
                | "请仅授权一个分组"
                | "检测到多个分组，已停止查询"
                | "未找到授权账号"
        ) {
            self.cache = V::Null;
        }
        self.restore()
    }
}
#[test]
fn cache_transitions() {
    let mut c = Config::default();
    let mut a = demo();
    a.remember(&mut c);
    let b = c.fallback("timeout");
    assert!(b.rows[0].warn);
    assert_eq!(b.rows[0].display(0), Some(56));
    assert_eq!(b.rows[0].display(1), Some(58));
    let mut partial = demo();
    partial.rows[0].windows[1] = Window::default();
    partial.rows[0].windows[0].pct = Some(43);
    partial.remember(&mut c);
    assert!(partial.rows[0].warn);
    assert_eq!(partial.rows[0].display(1), Some(58));
    assert_eq!(partial.rows[0].display(0), Some(43));
    let mut recovered = demo();
    recovered.remember(&mut c);
    assert!(!recovered.rows[0].warn);
    assert_eq!(recovered.rows[0].display(0), Some(56));
    let mut changed = demo();
    changed.rows.truncate(1);
    changed.rows[0].show[0] = false;
    changed.remember(&mut c);
    assert_eq!(c.restore().rows.len(), 1);
    assert_eq!(c.restore().rows[0].display(0), None);
    assert!(c.fallback("请检查 accounts.read").rows.is_empty());
    assert!(c.fallback("timeout").rows.is_empty());
}
#[test]
fn cache_expiry_and_encryption() {
    let mut c = Config::default();
    demo().remember(&mut c);
    let plain = json!(["host", "sample", "id", "rings", c.cache]).to_string();
    let b = protect(plain.as_bytes(), true).unwrap();
    let mut cfg = unpack(&b).unwrap();
    let mut d = cfg.fallback("network");
    d.rows[0].windows[0].end = Some(now() - 1);
    assert_eq!(d.rows[0].display(0), Some(56));
    assert_eq!(d.rows[0].windows[0].left(), None);
    let mut other = demo();
    other.group = Some(12);
    other.rows[0].windows = [Window::default(); 2];
    other.remember(&mut cfg);
    assert_eq!(other.rows[0].display(0), None);
}
