// รายการแชท — พอร์ตจาก _list (mac) / Get-SessionRows (Windows) ให้แถว/ไฟล์ cache ออกมาเหมือนเดิมทุกไบต์
use crate::ctx::{p2s, same_path, starts_with_ci, Ctx};
use chrono::{DateTime, Local};
use regex::bytes::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::SystemTime;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tag {
    Claude,
    Codex,
    Kimi,
    Gemini,
}

impl Tag {
    /// ช่องค่ายในแถว — mac เติมช่องว่างให้กว้าง 6 แบบสคริปต์เดิม
    fn col(self) -> &'static str {
        match (self, cfg!(windows)) {
            (Tag::Claude, _) => "claude",
            (Tag::Codex, false) => "codex ",
            (Tag::Codex, true) => "codex",
            (Tag::Kimi, false) => "kimi  ",
            (Tag::Kimi, true) => "kimi",
            (Tag::Gemini, _) => "gemini",
        }
    }
}

pub struct Item {
    pub out: PathBuf, // ช่องที่ 1 (kimi = โฟลเดอร์ session)
    pub f: PathBuf,   // ไฟล์อ้างอิง (kimi = state.json)
    pub tag: Tag,
    pub mtime: SystemTime,
    pub bytes: u64,
}

pub fn uuid_re() -> &'static regex::Regex {
    static R: OnceLock<regex::Regex> = OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}").unwrap())
}

fn is_file(p: &Path) -> bool {
    fs::symlink_metadata(p).map(|m| m.file_type().is_file()).unwrap_or(false)
}

fn list_dir(p: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = match fs::read_dir(p) {
        Ok(rd) => rd.filter_map(|e| e.ok().map(|e| e.path())).collect(),
        Err(_) => vec![],
    };
    v.sort();
    v
}

fn is_dir_nofollow(p: &Path) -> bool {
    fs::symlink_metadata(p).map(|m| m.file_type().is_dir()).unwrap_or(false)
}

/// find แบบไม่ตามลิงก์ข้างใน (จุดเริ่มตามได้)
fn walk(dir: &Path, depth: usize, out: &mut Vec<(PathBuf, usize)>) {
    for p in list_dir(dir) {
        if is_dir_nofollow(&p) {
            walk(&p, depth + 1, out);
        } else if is_file(&p) {
            out.push((p, depth + 1));
        }
    }
}

fn ext_is(p: &Path, e: &str) -> bool {
    p.extension().map(|x| x == e).unwrap_or(false)
}

pub fn collect(ctx: &Ctx) -> Vec<Item> {
    let mut v: Vec<(Tag, PathBuf)> = vec![];
    for r in &ctx.claude_roots {
        for d in list_dir(&r.join("projects")) {
            if !d.is_dir() {
                continue;
            }
            for f in list_dir(&d) {
                if ext_is(&f, "jsonl") && is_file(&f) {
                    v.push((Tag::Claude, f));
                }
            }
        }
    }
    for r in &ctx.codex_roots {
        for sub in ["sessions", "archived_sessions"] {
            let mut fs_ = vec![];
            walk(&r.join(sub), 0, &mut fs_);
            for (f, _) in fs_ {
                if ext_is(&f, "jsonl") {
                    v.push((Tag::Codex, f));
                }
            }
        }
    }
    for a in list_dir(&ctx.home.join(".kimi-code").join("sessions")) {
        if !a.is_dir() {
            continue;
        }
        for b in list_dir(&a) {
            let s = b.join("state.json");
            if b.is_dir() && is_file(&s) {
                v.push((Tag::Kimi, s));
            }
        }
    }
    let gt = ctx.home.join(".gemini").join("tmp");
    if cfg!(windows) {
        for a in list_dir(&gt) {
            for f in list_dir(&a.join("chats")) {
                if ext_is(&f, "json") && is_file(&f) {
                    v.push((Tag::Gemini, f));
                }
            }
        }
    } else {
        // find tmp -mindepth 2 -path '*/chats/*' -name '*.json'
        let mut fs_ = vec![];
        walk(&gt, 0, &mut fs_);
        for (f, depth) in fs_ {
            let rel = p2s(f.strip_prefix(&gt).unwrap_or(&f));
            if depth >= 2 && ext_is(&f, "json") && format!("/{}", rel).contains("/chats/") {
                v.push((Tag::Gemini, f));
            }
        }
    }
    let mut items: Vec<Item> = v
        .into_iter()
        .filter_map(|(tag, f)| {
            let md = fs::metadata(&f).ok()?;
            let mtime = md.modified().ok()?;
            let (out, bytes) = if tag == Tag::Kimi {
                let d = f.parent()?.to_path_buf();
                let b = dir_bytes(&d);
                (d, b)
            } else {
                (f.clone(), md.len())
            };
            Some(Item { out, f, tag, mtime, bytes })
        })
        .collect();
    // mac: sort -rn ของ "epoch\ttag\tpath" — วินาทีเท่ากันเทียบ "tag\tpath" ถอยหลัง · Windows: เวลาเต็มมากไปน้อย
    let key = |i: &Item| -> (i64, String) {
        let d = i.mtime.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        (d, format!("{}\t{}", i.tag.col(), p2s(&i.f)))
    };
    if cfg!(windows) {
        items.sort_by_key(|i| std::cmp::Reverse(i.mtime));
    } else {
        items.sort_by_cached_key(|i| std::cmp::Reverse(key(i)));
    }
    items
}

fn dir_bytes(d: &Path) -> u64 {
    let mut v = vec![];
    walk(d, 0, &mut v);
    v.iter().filter_map(|(p, _)| fs::symlink_metadata(p).ok()).map(|m| m.len()).sum()
}

// ---------------- ขนาด / เวลา ----------------
/// du -sh ของ macOS (humanize_number len 5, HN_DECIMAL|HN_B, หาร 1024)
#[cfg(not(windows))]
pub fn du_h(p: &Path) -> String {
    use std::os::unix::fs::MetadataExt;
    fn blocks(p: &Path) -> u64 {
        let Ok(m) = fs::symlink_metadata(p) else { return 0 };
        let mut b = m.blocks() * 512;
        if m.file_type().is_dir() {
            for c in list_dir(p) {
                b += blocks(&c);
            }
        }
        b
    }
    humanize(blocks(p))
}

#[cfg(not(windows))]
pub fn humanize(bytes: u64) -> String {
    const U: [&str; 7] = ["B", "K", "M", "G", "T", "P", "E"];
    let (mut q, mut r, mut i) = (bytes, 0u64, 0usize);
    while (q >= 1000 || (q == 999 && r >= 973)) && i < 6 {
        r = q % 1024;
        q /= 1024;
        i += 1;
    }
    if i > 0 && (q < 9 || (q == 9 && r < 973)) {
        let s1 = q + ((r * 10 + 512) / 1024 / 10);
        let s2 = ((r * 10 + 512) / 1024) % 10;
        format!("{}.{}{}", s1, s2, U[i])
    } else {
        format!("{}{}", q + (r + 512) / 1024, U[i])
    }
}

/// Format-Size ของ Windows
#[cfg(windows)]
pub fn fmt_size(b: u64) -> String {
    let f = b as f64;
    const KB: f64 = 1024.0;
    // "{0:N1}" ของ .NET — ทศนิยม 1 ตำแหน่ง + คั่นหลักพัน
    let n1 = |x: f64| {
        let s = format!("{:.1}", x);
        let (i, d) = s.split_once('.').unwrap_or((&s, "0"));
        let mut g = String::new();
        for (k, ch) in i.chars().enumerate() {
            if k > 0 && (i.len() - k) % 3 == 0 {
                g.push(',');
            }
            g.push(ch);
        }
        format!("{}.{}", g, d)
    };
    if f >= KB * KB * KB {
        format!("{}G", n1(f / (KB * KB * KB)))
    } else if f >= KB * KB {
        format!("{}M", n1(f / (KB * KB)))
    } else if f >= KB {
        format!("{}K", n1(f / KB))
    } else {
        format!("{}", b)
    }
}

pub fn fmt_dt(t: SystemTime) -> String {
    let d: DateTime<Local> = t.into();
    d.format("%d/%m %H:%M").to_string()
}

/// key ของ cache: mac = epoch วินาที (stat %m), Windows = LastWriteTime.Ticks (เวลาท้องถิ่น)
pub fn time_key(t: SystemTime) -> String {
    let d: DateTime<Local> = t.into();
    if cfg!(windows) {
        let n = d.naive_local().and_utc();
        let ticks = (n.timestamp() as i128 + 62_135_596_800) * 10_000_000 + (n.timestamp_subsec_nanos() as i128) / 100;
        ticks.to_string()
    } else {
        d.timestamp().to_string()
    }
}

// ---------------- อ่านไฟล์ ----------------
#[cfg(not(windows))]
fn read_head(p: &Path, limit: u64) -> Vec<u8> {
    use std::io::Read;
    let mut v = vec![];
    if let Ok(f) = File::open(p) {
        let _ = f.take(limit).read_to_end(&mut v);
    }
    v
}

/// บรรทัดที่สมบูรณ์จาก head -c N (บรรทัดสุดท้ายที่ถูกตัดกลางทิ้ง — jq parse ไม่ผ่านอยู่แล้ว)
#[cfg(not(windows))]
fn head_lines(p: &Path, limit: u64) -> Vec<Vec<u8>> {
    let full = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    let buf = read_head(p, limit);
    let mut lines: Vec<Vec<u8>> = buf.split(|&b| b == b'\n').map(|l| l.to_vec()).collect();
    if full > limit && !buf.ends_with(b"\n") {
        lines.pop();
    }
    lines
}

fn first_n_lines(p: &Path, n: usize) -> Vec<Vec<u8>> {
    let Ok(f) = File::open(p) else { return vec![] };
    let mut r = BufReader::new(f);
    let mut out = vec![];
    for _ in 0..n {
        let mut l = vec![];
        match r.read_until(b'\n', &mut l) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                while l.last() == Some(&b'\n') || l.last() == Some(&b'\r') {
                    l.pop();
                }
                out.push(l);
            }
        }
    }
    out
}

/// ค่าที่จับได้ล่าสุดของ `"key":"..."` ทั้งไฟล์ อ่านจาก byte `from` (สแกนแบบสตรีม ไม่โหลดทั้งไฟล์)
fn last_quoted(p: &Path, key: &[u8], from: u64) -> Option<String> {
    let mut f = File::open(p).ok()?;
    if from > 0 {
        f.seek(SeekFrom::Start(from)).ok()?;
    }
    let mut r = BufReader::with_capacity(1 << 20, f);
    let finder = memchr::memmem::Finder::new(key);
    let mut last: Option<Vec<u8>> = None;
    let mut line = vec![];
    loop {
        line.clear();
        match r.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let mut pos = 0;
        while let Some(i) = finder.find(&line[pos..]) {
            let s = pos + i + key.len();
            match memchr::memchr(b'"', &line[s..]) {
                Some(e) => {
                    last = Some(line[s..s + e].to_vec());
                    pos = s + e + 1;
                }
                None => break,
            }
        }
    }
    last.map(|v| String::from_utf8_lossy(&v).into_owned())
}

pub fn trunc(s: &str) -> String {
    s.chars().take(200).collect()
}

/// jq -r ของค่าเดี่ยว
fn jq_raw(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

// ---------------- ชื่อแชท ----------------
/// ชื่อแชทใหม่ (ไม่เจอใน cache) — mac: label_of (คืนค่าพร้อมช่องว่างท้ายแบบ `echo | tr`) / Windows: Get-*Label
pub fn label_of(it: &Item) -> String {
    #[cfg(windows)]
    {
        win_label(it)
    }
    #[cfg(not(windows))]
    {
        let t = mac_label(it);
        let t = if t.is_empty() { "(ว่าง)".to_string() } else { t };
        // label_of ... | tr '\t\n' '  ' — newline ท้ายของ echo กลายเป็นช่องว่าง
        format!("{} ", t.replace(['\t', '\n'], " "))
    }
}

#[cfg(not(windows))]
fn first_line_not_lt(texts: &[String]) -> String {
    for t in texts {
        for l in t.split('\n') {
            if !l.starts_with('<') {
                return l.to_string();
            }
        }
    }
    String::new()
}

#[cfg(not(windows))]
fn mac_label(it: &Item) -> String {
    let f = &it.f;
    match it.tag {
        Tag::Codex => {
            let name = p2s(Path::new(f.file_name().unwrap_or_default()));
            if let Some(m) = uuid_re().find(&name) {
                if let Some(t) = codex_index_name(f, m.as_str()) {
                    return trunc(&t);
                }
            }
            // jq: response_item ของ user → input_text ที่ไม่ขึ้นต้นด้วย < → บรรทัดแรก
            for l in head_lines(f, 500_000) {
                if l.iter().all(|b| b.is_ascii_whitespace()) {
                    continue;
                }
                let Ok(v) = serde_json::from_slice::<Value>(&l) else { break };
                if v["type"] == "response_item" && v["payload"]["role"] == "user" {
                    let items: Vec<&Value> = match &v["payload"]["content"] {
                        Value::Array(a) => a.iter().collect(),
                        Value::Object(o) => o.values().collect(),
                        _ => vec![],
                    };
                    for c in items {
                        if !c.is_object() {
                            return String::new();
                        }
                        if c["type"] == "input_text" {
                            let Some(t) = c["text"].as_str() else { return String::new() };
                            if !t.starts_with('<') {
                                return trunc(t.split('\n').next().unwrap_or(""));
                            }
                        }
                    }
                }
            }
            String::new()
        }
        Tag::Kimi => {
            let st: Value = fs::read(f).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
            let mut t = match &st["title"] {
                Value::Null | Value::Bool(false) => String::new(),
                v => jq_raw(v),
            };
            if t.is_empty() || t == "New Session" {
                t = String::new();
                let wire = f.parent().unwrap().join("agents").join("main").join("wire.jsonl");
                let Ok(fh) = File::open(&wire) else { return t };
                'outer: for l in BufReader::new(fh).split(b'\n').map_while(Result::ok) {
                    if l.iter().all(|b| b.is_ascii_whitespace()) {
                        continue;
                    }
                    let Ok(v) = serde_json::from_slice::<Value>(&l) else { break };
                    if v["type"] == "turn.prompt" && v["origin"]["kind"] == "user" {
                        if let Value::Array(a) = &v["input"] {
                            for p in a {
                                if p["type"] == "text" {
                                    t = jq_raw(&p["text"]).split('\n').next().unwrap_or("").to_string();
                                    break 'outer;
                                }
                            }
                        }
                    }
                }
            }
            trunc(&t)
        }
        Tag::Gemini => {
            let d: Value = fs::read(f).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
            if let Value::Array(ms) = &d["messages"] {
                for m in ms {
                    if m["type"] == "user" {
                        if let Value::Array(cs) = &m["content"] {
                            for c in cs {
                                match &c["text"] {
                                    Value::Null | Value::Bool(false) => {}
                                    v => return trunc(jq_raw(v).split('\n').next().unwrap_or("")),
                                }
                            }
                        }
                    }
                }
            }
            String::new()
        }
        Tag::Claude => {
            if let Some(t) = last_quoted(f, b"\"customTitle\":\"", 0) {
                if !t.is_empty() {
                    return trunc(&t);
                }
            }
            let mut texts = vec![];
            for l in head_lines(f, 300_000) {
                if l.iter().all(|b| b.is_ascii_whitespace()) {
                    continue;
                }
                let Ok(v) = serde_json::from_slice::<Value>(&l) else { break };
                if v["type"] == "user" && v["isMeta"] != Value::Bool(true) {
                    match &v["message"]["content"] {
                        Value::String(s) => texts.push(s.clone()),
                        Value::Array(a) => {
                            let parts: Vec<String> = a
                                .iter()
                                .filter(|x| x["type"] == "text")
                                .map(|x| match &x["text"] {
                                    Value::Null => String::new(),
                                    t => jq_raw(t),
                                })
                                .collect();
                            texts.push(parts.join(" "));
                        }
                        _ => break,
                    }
                    // พอแล้วถ้าได้บรรทัดที่ไม่ขึ้นต้นด้วย <
                    let r = first_line_not_lt(&texts);
                    if !r.is_empty() || texts.iter().any(|t| t.split('\n').any(|l| !l.starts_with('<'))) {
                        return trunc(&r);
                    }
                }
            }
            trunc(&first_line_not_lt(&texts))
        }
    }
}

/// session_index.jsonl: บรรทัดสุดท้ายที่มี "<id>" → thread_name
fn codex_index_name(f: &Path, id: &str) -> Option<String> {
    let idx = codex_root(f).join("session_index.jsonl");
    let needle = format!("\"{}\"", id);
    let fh = File::open(idx).ok()?;
    let mut last = None;
    for l in BufReader::new(fh).split(b'\n').map_while(Result::ok) {
        if memchr::memmem::find(&l, needle.as_bytes()).is_some() {
            last = Some(l);
        }
    }
    let v: Value = serde_json::from_slice(&last?).ok()?;
    match &v["thread_name"] {
        Value::Null | Value::Bool(false) => None,
        t => {
            let s = jq_raw(t);
            if s.is_empty() {
                None
            } else {
                Some(s)
            }
        }
    }
}

/// root ของไฟล์ codex (ตัดตั้งแต่ /sessions/ หรือ /archived_sessions/)
pub fn codex_root(f: &Path) -> PathBuf {
    let s = p2s(f);
    #[cfg(windows)]
    {
        let re = regex::Regex::new(r"(?i)^(.*?)\\(archived_)?sessions\\").unwrap();
        if let Some(c) = re.captures(&s) {
            return PathBuf::from(&c[1]);
        }
        crate::ctx::Ctx::new().home.join(".codex")
    }
    #[cfg(not(windows))]
    {
        if let Some(i) = s.rfind("/archived_sessions/") {
            return PathBuf::from(&s[..i]);
        }
        if let Some(i) = s.rfind("/sessions/") {
            return PathBuf::from(&s[..i]);
        }
        PathBuf::from(s)
    }
}

#[cfg(windows)]
fn win_label(it: &Item) -> String {
    let f = &it.f;
    let parse = |l: &[u8]| serde_json::from_slice::<Value>(l).ok();
    let l = match it.tag {
        Tag::Claude => {
            if let Some(t) = last_quoted(f, b"\"customTitle\":\"", 0).filter(|t| !t.is_empty()) {
                return trunc(&t);
            }
            for l in first_n_lines(f, 200) {
                let Some(o) = parse(&l) else { continue };
                if o["type"] == "user" && !truthy(&o["isMeta"]) {
                    let text = match &o["message"]["content"] {
                        Value::String(s) => s.clone(),
                        Value::Array(a) => a.iter().filter(|p| p["type"] == "text").map(|p| p["text"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>().join(" "),
                        _ => String::new(),
                    };
                    if !text.is_empty() && !text.starts_with('<') {
                        return trunc(&text);
                    }
                }
            }
            None
        }
        Tag::Codex => {
            let name = f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            if let Some(m) = uuid_re().find(&name) {
                if let Some(t) = codex_index_name(f, m.as_str()) {
                    return trunc(&t);
                }
            }
            for l in first_n_lines(f, 200) {
                let Some(o) = parse(&l) else { continue };
                if o["type"] == "response_item" && o["payload"]["role"] == "user" {
                    if let Value::Array(a) = &o["payload"]["content"] {
                        for c in a {
                            if c["type"] == "input_text" {
                                if let Some(t) = c["text"].as_str() {
                                    if !t.is_empty() && !t.starts_with('<') {
                                        return trunc(t);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            None
        }
        Tag::Kimi => {
            let st: Value = fs::read(f).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
            if let Some(t) = st["title"].as_str() {
                if !t.is_empty() && t != "New Session" {
                    return trunc(t);
                }
            }
            let wire = f.parent().unwrap().join("agents").join("main").join("wire.jsonl");
            let mut found = None;
            if let Ok(fh) = File::open(&wire) {
                'o: for l in BufReader::new(fh).split(b'\n').map_while(Result::ok) {
                    let Some(o) = parse(&l) else { continue };
                    if o["type"] == "turn.prompt" && o["origin"]["kind"] == "user" {
                        if let Value::Array(a) = &o["input"] {
                            for p in a {
                                if p["type"] == "text" {
                                    if let Some(t) = p["text"].as_str().filter(|t| !t.is_empty()) {
                                        found = Some(t.to_string());
                                        break 'o;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            found.map(|t| trunc(&t))
        }
        Tag::Gemini => {
            let d: Value = fs::read(f).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
            let mut r = None;
            if let Value::Array(ms) = &d["messages"] {
                'g: for m in ms {
                    if m["type"] == "user" {
                        if let Value::Array(cs) = &m["content"] {
                            for c in cs {
                                if let Some(t) = c["text"].as_str().filter(|t| !t.is_empty()) {
                                    r = Some(trunc(t));
                                    break 'g;
                                }
                            }
                        }
                    }
                }
            }
            r
        }
    };
    l.unwrap_or_else(|| "(ว่าง)".to_string())
}

#[cfg(windows)]
fn truthy(v: &Value) -> bool {
    !matches!(v, Value::Null | Value::Bool(false)) && v != &Value::String(String::new()) && v.as_i64() != Some(0)
}

// ---------------- โฟลเดอร์ที่แชททำงาน (cwd) ----------------
fn cwd_re_mac() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r#""cwd":"([^"]*)""#).unwrap())
}

fn cwd_re_win() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r#""cwd"\s*:\s*"((?:[^"\\]|\\.)*)""#).unwrap())
}

fn read_text(p: &Path) -> Option<String> {
    fs::read(p).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
}

fn all_cwd_raw(f: &Path, re: &Regex) -> Vec<String> {
    let Ok(fh) = File::open(f) else { return vec![] };
    let mut out = vec![];
    let finder = memchr::memmem::Finder::new(b"\"cwd\"");
    for l in BufReader::with_capacity(1 << 20, fh).split(b'\n').map_while(Result::ok) {
        if finder.find(&l).is_none() {
            continue;
        }
        for c in re.captures_iter(&l) {
            out.push(String::from_utf8_lossy(&c[1]).into_owned());
        }
    }
    out
}

/// ทุกโฟลเดอร์ที่แชทเคยทำงาน (จำนวนครั้ง, path) มากไปน้อย — ไม่นับ ~ และที่เก็บแชท
pub fn cwds_of(ctx: &Ctx, it: &Item) -> Vec<(usize, String)> {
    let raw: Vec<String> = match it.tag {
        Tag::Claude | Tag::Codex => {
            if cfg!(windows) {
                all_cwd_raw(&it.f, cwd_re_win()).into_iter().map(|s| s.replace("\\\\", "\\").replace("\\/", "/")).collect()
            } else {
                all_cwd_raw(&it.f, cwd_re_mac())
            }
        }
        Tag::Kimi => {
            let st: Value = fs::read(&it.f).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
            let v = match (&st["cwd"], &st["workDir"]) {
                (c, _) if !matches!(c, Value::Null | Value::Bool(false)) => jq_raw(c),
                (_, w) if !matches!(w, Value::Null | Value::Bool(false)) => jq_raw(w),
                _ => String::new(),
            };
            v.split('\n').map(str::to_string).collect()
        }
        Tag::Gemini => {
            let pr = it.f.parent().and_then(Path::parent).map(|d| d.join(".project_root"));
            let t = pr.and_then(|p| read_text(&p)).unwrap_or_default();
            if cfg!(windows) {
                vec![t.trim().to_string()]
            } else {
                t.split('\n').map(str::to_string).collect()
            }
        }
    };
    let home = ctx.home_s();
    if cfg!(windows) {
        let skip = [format!("{}\\.claude\\projects", home), format!("{}\\.claude\\.ccrm", home)];
        let mut order: Vec<String> = vec![];
        let mut cnt: HashMap<String, (usize, String)> = HashMap::new();
        let file_re = regex::Regex::new(r"^file:///?([A-Za-z]:.*)$").unwrap();
        for d in raw {
            if d.is_empty() {
                continue;
            }
            let mut d = d;
            let lower = d.to_lowercase();
            if lower.starts_with("file://") {
                d = match file_re.captures(&d) {
                    Some(c) => c[1].to_string(),
                    None => d[7..].to_string(),
                };
            }
            let d = d.replace("%20", " ").replace('/', "\\");
            let d = d.trim_end_matches('\\').to_string();
            if d.is_empty() || same_path(&d, &home) || same_path(&d, &format!("{}\\.claude", home)) {
                continue;
            }
            if skip.iter().any(|s| same_path(&d, s) || starts_with_ci(&d, &format!("{}\\", s))) {
                continue;
            }
            let k = d.to_lowercase();
            match cnt.get_mut(&k) {
                Some(e) => e.0 += 1,
                None => {
                    cnt.insert(k.clone(), (1, d));
                    order.push(k);
                }
            }
        }
        let mut v: Vec<(usize, String)> = order.into_iter().map(|k| cnt.remove(&k).unwrap()).collect();
        v.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase())));
        v
    } else {
        let mp = format!("{}/.claude", home);
        let mut cnt: HashMap<String, usize> = HashMap::new();
        for d in raw.into_iter().filter(|s| !s.is_empty()) {
            *cnt.entry(d).or_insert(0) += 1;
        }
        // sort | uniq -c | sort -rn — เสมอกันเรียงจากท้ายบรรทัดถอยหลัง
        let mut v: Vec<(usize, String)> = cnt.into_iter().map(|(k, c)| (c, k)).collect();
        v.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.as_bytes().cmp(a.1.as_bytes())));
        v.into_iter()
            .filter_map(|(c, d)| {
                let d = d.strip_prefix("file://").map(str::to_string).unwrap_or(d);
                let d = d.replace("%20", " ");
                let d = d.strip_suffix('/').map(str::to_string).unwrap_or(d);
                let bad = d == home
                    || d == mp
                    || d == format!("{}/projects", mp)
                    || d.starts_with(&format!("{}/projects/", mp))
                    || d.starts_with(&format!("{}/.ccrm", mp));
                if bad {
                    None
                } else {
                    Some((c, d))
                }
            })
            .collect()
    }
}

/// โฟลเดอร์หลักของแชท = ที่ใช้บ่อยที่สุด (ไม่มี = cwd แรก)
pub fn cwd_of(ctx: &Ctx, it: &Item) -> String {
    if let Some((_, d)) = cwds_of(ctx, it).into_iter().next() {
        return d;
    }
    if cfg!(windows) {
        let n = match it.tag {
            Tag::Claude => 40,
            Tag::Codex => 5,
            Tag::Kimi => {
                let st: Value = fs::read(&it.f).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
                return st["cwd"].as_str().filter(|s| !s.is_empty()).or(st["workDir"].as_str()).unwrap_or("").to_string();
            }
            Tag::Gemini => {
                let pr = it.f.parent().and_then(Path::parent).map(|d| d.join(".project_root"));
                return pr.and_then(|p| read_text(&p)).map(|s| s.trim().to_string()).unwrap_or_default();
            }
        };
        for l in first_n_lines(&it.f, n) {
            if let Some(c) = cwd_re_win().captures(&l) {
                return String::from_utf8_lossy(&c[1]).replace("\\\\", "\\");
            }
        }
        String::new()
    } else {
        if matches!(it.tag, Tag::Claude | Tag::Codex) {
            if let Some(v) = all_cwd_raw(&it.f, cwd_re_mac()).into_iter().next() {
                return v;
            }
        }
        String::new()
    }
}

// ---------------- cache ----------------
pub fn read_lines(p: &Path) -> Vec<String> {
    match fs::read(p) {
        Ok(b) => String::from_utf8_lossy(&b).lines().map(|l| l.trim_end_matches('\r').to_string()).collect(),
        Err(_) => vec![],
    }
}

const NL: &str = if cfg!(windows) { "\r\n" } else { "\n" };

pub fn append(p: &Path, line: &str) {
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(p) {
        let _ = f.write_all(format!("{}{}", line, NL).as_bytes());
    }
}

/// cache โฟลเดอร์หลักของแชท (cwd4.tsv): path<TAB>ขนาดไฟล์แชท<TAB>cwd — ใช้ร่วมกับสคริปต์ (bash/PS) รูปแบบเดียวกัน
/// "-" หรือ ~ = ตอนจำยังไม่เจอโฟลเดอร์อื่น (แชทเริ่มที่ ~ แล้วค่อย cd เข้าโปรเจกต์) — ไฟล์แชทโตเมื่อไหร่คิดใหม่
/// รายการซ้ำ path เดียวกัน = บรรทัดหลังสุดชนะ · cwd3.tsv รุ่นก่อนย้ายมาครั้งแรกด้วยขนาด 0 (แถว -/~ จะถูกคิดใหม่ 1 รอบ)
pub struct CwdCache {
    pub path: PathBuf,
    map: HashMap<String, (u64, String)>,
}

impl CwdCache {
    pub fn load(path: PathBuf) -> CwdCache {
        if fs::metadata(&path).map(|m| m.len() == 0).unwrap_or(true) {
            let old = path.with_file_name(path.file_name().map(|n| n.to_string_lossy().replace("cwd4", "cwd3")).unwrap_or_default());
            if old != path && old.is_file() {
                let mut s = String::new();
                for l in read_lines(&old) {
                    if let Some((a, b)) = l.split_once('\t') {
                        s.push_str(&format!("{}\t0\t{}{}", a, b, NL));
                    }
                }
                if let Some(d) = path.parent() {
                    let _ = fs::create_dir_all(d);
                }
                let _ = fs::write(&path, s);
            }
        }
        let mut map = HashMap::new();
        for l in read_lines(&path) {
            let mut it = l.splitn(3, '\t');
            if let (Some(a), Some(b), Some(c)) = (it.next(), it.next(), it.next()) {
                map.insert(a.to_string(), (b.parse().unwrap_or(0), c.to_string()));
            }
        }
        CwdCache { path, map }
    }

    fn is_home(ctx: &Ctx, c: &str) -> bool {
        #[cfg(windows)]
        {
            crate::ctx::same_path(c.trim_end_matches('\\'), &ctx.home_s())
        }
        #[cfg(not(windows))]
        {
            c.trim_end_matches('/') == ctx.home_s()
        }
    }

    /// cwd ของแชท ("-" = ไม่เจอ) — คิดใหม่ถ้ายังไม่มี หรือเป็น -/~ แล้วไฟล์แชทโตจากตอนจำ
    pub fn get(&mut self, ctx: &Ctx, it: &Item) -> String {
        let f = p2s(&it.f);
        let sz = fs::metadata(&it.f).map(|m| m.len()).unwrap_or(0);
        if let Some((s, c)) = self.map.get(&f) {
            if (c != "-" && !Self::is_home(ctx, c)) || *s == sz {
                return c.clone();
            }
        }
        let c = cwd_of(ctx, it).replace(['\t', '\r', '\n'], " ");
        let c = if c.is_empty() { "-".to_string() } else { c };
        append(&self.path, &format!("{}\t{}\t{}", f, sz, c));
        self.map.insert(f, (sz, c.clone()));
        c
    }
}

struct LabelCache {
    path: PathBuf,
    map: HashMap<String, String>,       // "path\tck" → label
    by_path: HashMap<String, (u64, String)>, // ล่าสุดต่อ path (ck เป็นตัวเลข) — incremental scan ของ claude
}

impl LabelCache {
    fn load(path: PathBuf) -> LabelCache {
        let mut map = HashMap::new();
        let mut by_path = HashMap::new();
        for l in read_lines(&path) {
            let mut it = l.splitn(3, '\t');
            let (Some(a), Some(b), Some(c)) = (it.next(), it.next(), it.next()) else { continue };
            let k = format!("{}\t{}", a, b);
            if cfg!(windows) {
                map.insert(k, c.to_string());
            } else {
                map.entry(k).or_insert_with(|| c.to_string());
            }
            if let Ok(n) = b.parse::<u64>() {
                by_path.insert(a.to_string(), (n, c.to_string()));
            } else if !cfg!(windows) {
                // mac: tail -1 ของ path นั้น ไม่ว่า ck เป็นอะไร
                by_path.remove(a);
            }
        }
        LabelCache { path, map, by_path }
    }

    fn trim(&self) {
        let lines = read_lines(&self.path);
        if lines.len() > 5000 {
            let keep = lines[lines.len() - 2000..].join(NL) + NL;
            let tmp = self.path.with_extension("tsv.tmp");
            if fs::write(&tmp, keep).is_ok() {
                let _ = fs::rename(&tmp, &self.path);
            }
        }
    }
}

// ---------------- ไอคอนวอลต์ ----------------
struct VaultInfo {
    on: bool,
    enc_roots: Vec<String>,
    #[cfg(windows)]
    letter: char,
    #[cfg(windows)]
    in_vault: Vec<String>,
    #[cfg(windows)]
    proj_target: HashMap<String, String>,
    real_memo: HashMap<PathBuf, Option<String>>,
}

fn real(p: &Path) -> Option<String> {
    fs::canonicalize(p).ok().map(|r| crate::ctx::strip_verbatim(&p2s(&r)))
}

impl VaultInfo {
    fn new(ctx: &Ctx) -> VaultInfo {
        let mut vi = VaultInfo {
            on: false,
            enc_roots: vec![],
            #[cfg(windows)]
            letter: 'V',
            #[cfg(windows)]
            in_vault: vec![],
            #[cfg(windows)]
            proj_target: HashMap::new(),
            real_memo: HashMap::new(),
        };
        let mut roots: Vec<PathBuf> = ctx.claude_roots.clone();
        roots.extend(ctx.codex_roots.iter().cloned());
        roots.push(ctx.home.join(".kimi-code"));
        roots.push(ctx.home.join(".gemini"));
        #[cfg(windows)]
        {
            let Some(l) = ctx.vault_letter() else { return vi };
            vi.on = true;
            vi.letter = l;
            let pre = format!("{}:\\", l);
            for r in roots {
                if let Some(rp) = real(&r) {
                    if starts_with_ci(&rp, &pre) {
                        vi.enc_roots.push(format!("{}\\", p2s(&r).trim_end_matches('\\')));
                    }
                }
            }
            vi.in_vault.push(pre.clone());
            for k in [".claude", ".codex", ".kimi-code", ".gemini"] {
                vi.in_vault.push(format!("{}\\", p2s(&ctx.home.join(k))));
            }
            for ln in read_lines(Path::new(&format!("{}ext-links.txt", pre))) {
                let a: Vec<&str> = ln.split('|').collect();
                if a.len() == 2 {
                    let k = a[0].trim_end_matches('\\').to_string();
                    vi.in_vault.push(format!("{}\\", k));
                    vi.proj_target.insert(k.to_lowercase(), format!("{}{}", pre, a[1]));
                }
            }
        }
        #[cfg(not(windows))]
        {
            if !ctx.vault_on() {
                return vi;
            }
            vi.on = true;
            let mp = p2s(&ctx.vault_mp());
            for r in roots {
                if let Some(rp) = real(&r) {
                    if rp == mp || rp.starts_with(&format!("{}/", mp)) {
                        vi.enc_roots.push(format!("{}/", p2s(&r)));
                    }
                }
            }
        }
        vi
    }

    /// ไอคอนหน้าแถว + ข้อความเสริมบรรทัด 📂
    fn icon(&mut self, ctx: &Ctx, it: &Item, cw: &str, cwd_show: &mut String) -> String {
        if !self.on {
            return String::new();
        }
        let f = p2s(&it.f);
        let mut ic = "  ".to_string();
        if self.enc_roots.iter().any(|r| starts_with_ci(&f, r)) {
            ic = ctx.ic.lock.clone();
        }
        #[cfg(windows)]
        {
            let pre = format!("{}:\\", self.letter);
            if ic == "  " {
                let parent = it.f.parent().map(Path::to_path_buf).unwrap_or_default();
                let rd = self.real_memo.entry(parent.clone()).or_insert_with(|| real(&parent)).clone();
                if rd.map(|r| starts_with_ci(&r, &pre)).unwrap_or(false) {
                    ic = ctx.ic.lock.clone();
                }
            }
            let mut pf = "  ".to_string();
            if !cw.is_empty() {
                let c = format!("{}\\", cw.trim_end_matches('\\'));
                for pre in &self.in_vault {
                    if starts_with_ci(&c, pre) {
                        pf = ctx.ic.dir.clone();
                        let tgt = self.proj_target.get(&pre.trim_end_matches('\\').to_lowercase());
                        cwd_show.push_str(&format!(
                            "   ({} อยู่ในวอลต์{})",
                            ctx.ic.lock.trim(),
                            tgt.map(|t| format!(": {}", t)).unwrap_or_default()
                        ));
                        break;
                    }
                }
            }
            format!("{}{} ", ic, pf)
        }
        #[cfg(not(windows))]
        {
            let mp = p2s(&ctx.vault_mp());
            let rp = if !cw.is_empty() && Path::new(cw).is_dir() {
                let k = PathBuf::from(cw);
                self.real_memo.entry(k.clone()).or_insert_with(|| real(&k)).clone()
            } else {
                None
            };
            match rp {
                Some(rp) if rp == mp || rp.starts_with(&format!("{}/", mp)) => {
                    ic.push_str(&ctx.ic.dir);
                    cwd_show.push_str(&format!("   (🔒 อยู่ในวอลต์: {})", ctx.show_p(&rp)));
                }
                _ => ic.push_str("  "),
            }
            ic.push(' ');
            ic
        }
    }
}

// ---------------- แถว ----------------
pub fn write_rows(ctx: &Ctx, w: &mut dyn Write) -> io::Result<()> {
    let items = collect(ctx);
    if items.is_empty() {
        return Ok(());
    }
    let mut lc = LabelCache::load(ctx.label_cache());
    let mut vi = VaultInfo::new(ctx);
    let mut cwdc = CwdCache::load(ctx.cwd_cache(vi.on));
    // codex rename เขียนแค่ session_index.jsonl — ผูก key กับเวลาของ index ด้วย
    let mut idx_ep = String::new();
    for r in &ctx.codex_roots {
        if let Ok(t) = fs::metadata(r.join("session_index.jsonl")).and_then(|m| m.modified()) {
            idx_ep.push_str(&time_key(t));
        }
    }
    let mut res = Ok(());
    for it in &items {
        let f = p2s(&it.f);
        let ck = match it.tag {
            Tag::Claude => it.bytes.to_string(),
            Tag::Codex => format!("{}-{}", time_key(it.mtime), idx_ep),
            _ => time_key(it.mtime),
        };
        let key = format!("{}\t{}", f, ck);
        let lbl = match lc.map.get(&key) {
            Some(l) => l.clone(),
            None => {
                let mut lbl = String::new();
                if it.tag == Tag::Claude {
                    if let Some((psz, plbl)) = lc.by_path.get(&f).cloned() {
                        if psz < it.bytes {
                            let nt = last_quoted(&it.f, b"\"customTitle\":\"", psz).map(|t| trunc(&t)).unwrap_or_default();
                            lbl = if nt.is_empty() { plbl } else { nt };
                        }
                    }
                }
                if lbl.is_empty() {
                    lbl = label_of(it);
                }
                let lbl = lbl.replace(['\t', '\r', '\n'], " ");
                append(&lc.path, &format!("{}\t{}\t{}", f, ck, lbl));
                lc.map.insert(key, lbl.clone());
                lbl
            }
        };
        let cw = cwdc.get(ctx, it);
        let cw = if cw == "-" { String::new() } else { cw };
        let mut cwd_show = if cw.is_empty() { "(แชทนี้ไม่ได้บันทึกโฟลเดอร์ไว้)".to_string() } else { ctx.show_p(&cw) };
        let ic = vi.icon(ctx, it, &cw, &mut cwd_show);
        #[cfg(windows)]
        let sz = fmt_size(it.bytes);
        #[cfg(not(windows))]
        let sz = format!("{:>7}", du_h(&it.out));
        let line = format!("{}\t{}{}\t{}\t{}\t{}\t{}\n", p2s(&it.out), ic, it.tag.col(), fmt_dt(it.mtime), sz, lbl, cwd_show);
        if let Err(e) = w.write_all(line.as_bytes()).and_then(|_| w.flush()) {
            res = Err(e); // fzf ปิดไปแล้ว (เลือกก่อนสแกนจบ)
            break;
        }
    }
    lc.trim();
    res
}
