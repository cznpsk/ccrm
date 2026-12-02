// Ctrl-E ของแชทที่ทำงานแค่ใน ~ — หาไฟล์ที่แชท "สร้าง/แก้" (ไม่นับไฟล์ที่แค่อ่าน) แล้วจัดกลุ่มเป็นรายการให้เลือกย้ายเข้าวอลต์
//   claude: tool_use Write / Edit / MultiEdit / NotebookEdit (input.file_path / notebook_path) · cwd จากบรรทัดนั้น
//   codex : apply_patch "*** Add File: / *** Update File: / *** Move to:" ใน function_call / custom_tool_call · cwd จาก turn_context
// กลุ่ม: ไฟล์ใต้ ~/<ที่ไม่ใช่โฟลเดอร์มาตรฐาน>/… หรือ ~/Desktop/<x>/… = ย้ายทั้งโฟลเดอร์ (โฟลเดอร์ลึกสุดที่ครอบไฟล์ทั้งหมดในสายนั้น
//   ถ้าข้างบนมีไฟล์บอกโปรเจกต์ (.git ฯลฯ) ใช้อันนั้น) · ไฟล์ที่วางตรง ~ หรือตรง ~/Desktop = ย้ายทีละไฟล์ไป <วอลต์>/home-files/<path เดิม>
// สคริปต์ bash (_home_files_of) และ PowerShell (Get-HomeFilesOf) ทำแบบเดียวกัน

use crate::ctx::{p2s, starts_with_ci, Ctx};
use crate::list::{Item, Tag};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Component, Path, PathBuf};

pub const MARKERS: [&str; 21] = [
    ".git", "package.json", "composer.json", "pyproject.toml", "requirements.txt", "setup.py", "go.mod", "Cargo.toml", "pom.xml", "build.gradle", "Gemfile", "pubspec.yaml",
    "deno.json", "Makefile", "CMakeLists.txt", "CLAUDE.md", "AGENTS.md", ".claude", "next.config.js", "vite.config.ts", "tsconfig.json",
];

/// โฟลเดอร์มาตรฐานใต้ ~ — ไม่ย้ายทั้งก้อน (ไฟล์ที่วางตรงนั้น = ย้ายทีละไฟล์ · โฟลเดอร์ย่อยข้างใน = ย้ายได้)
fn std_dirs() -> &'static [&'static str] {
    if cfg!(windows) {
        &["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos", "OneDrive", "Favorites", "Links", "Saved Games", "Contacts", "Searches", "3D Objects"]
    } else {
        &["Desktop", "Documents", "Downloads", "Pictures", "Music", "Movies", "Public", "Sites", "Dropbox", "Google Drive", "OneDrive"]
    }
}

/// ห้ามแตะทั้งสาย (ของระบบ/โปรแกรม)
fn never_dirs() -> &'static [&'static str] {
    if cfg!(windows) {
        &["AppData", "bin", "scoop", "go", "node_modules"]
    } else {
        &["Library", "Applications", "bin", "go", "node_modules"]
    }
}

fn eq(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.to_lowercase() == b.to_lowercase()
    } else {
        a == b
    }
}

/// ตัด ./ .. ออกแบบไม่แตะดิสก์
fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            o => out.push(o.as_os_str()),
        }
    }
    out
}

fn resolve(ctx: &Ctx, raw: &str, cwd: &str) -> Option<PathBuf> {
    let raw = raw.trim().trim_matches('"');
    if raw.is_empty() {
        return None;
    }
    let raw = if cfg!(windows) { raw.replace('/', "\\") } else { raw.to_string() };
    let p = if let Some(r) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        ctx.home.join(r)
    } else {
        let pp = PathBuf::from(&raw);
        if pp.is_absolute() {
            pp
        } else if !cwd.is_empty() {
            PathBuf::from(cwd).join(pp)
        } else {
            ctx.home.join(pp)
        }
    };
    Some(normalize(&p))
}

/// ข้อความใน payload ของ codex → path จากหัว patch · ถ้าเป็นโค้ดที่ฝัง patch ใน string ("\\n*** Add File: …") คลาย escape อีกชั้น
fn patch_paths(s: &str, out: &mut Vec<String>) {
    fn scan(s: &str, out: &mut Vec<String>) -> bool {
        let mut hit = false;
        for l in s.lines() {
            let l = l.trim_end_matches('\r');
            for pre in ["*** Add File: ", "*** Update File: ", "*** Move to: "] {
                if let Some(r) = l.strip_prefix(pre) {
                    out.push(r.trim().to_string());
                    hit = true;
                }
            }
        }
        hit
    }
    if !s.contains("*** ") {
        return;
    }
    if scan(s, out) {
        return;
    }
    // ฝังใน string literal: \n = ขึ้นบรรทัด, \\ = \, \" = "
    let mut u = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.peek() {
                Some('n') => {
                    u.push('\n');
                    it.next();
                }
                Some('\\') => {
                    u.push('\\');
                    it.next();
                }
                Some('"') => {
                    u.push('"');
                    it.next();
                }
                Some('t') => {
                    u.push('\t');
                    it.next();
                }
                _ => u.push(c),
            }
        } else {
            u.push(c);
        }
    }
    scan(&u, out);
}

fn strings_in(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(a) => a.iter().for_each(|x| strings_in(x, out)),
        Value::Object(o) => o.values().for_each(|x| strings_in(x, out)),
        _ => {}
    }
}

/// path ของไฟล์ที่แชทสร้าง/แก้ (ยังไม่กรอง) เรียงตามครั้งแรกที่เจอ
pub fn raw_touched(ctx: &Ctx, it: &Item) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![];
    let Ok(f) = fs::File::open(&it.f) else { return out };
    let rd = BufReader::new(f);
    let mut cwd = String::new();
    for line in rd.split(b'\n').map_while(Result::ok) {
        match it.tag {
            Tag::Claude => {
                if memchr::memmem::find(&line, b"\"tool_use\"").is_none() {
                    continue;
                }
                let Ok(v) = serde_json::from_slice::<Value>(&line) else { continue };
                let c = v["cwd"].as_str().unwrap_or("").to_string();
                if let Some(arr) = v["message"]["content"].as_array() {
                    for x in arr {
                        if x["type"] != "tool_use" {
                            continue;
                        }
                        let name = x["name"].as_str().unwrap_or("");
                        if !matches!(name, "Write" | "Edit" | "MultiEdit" | "NotebookEdit") {
                            continue;
                        }
                        let inp = &x["input"];
                        let fp = inp["file_path"].as_str().or_else(|| inp["notebook_path"].as_str()).unwrap_or("");
                        if let Some(p) = resolve(ctx, fp, &c) {
                            out.push(p);
                        }
                    }
                }
            }
            Tag::Codex => {
                let is_ctx = memchr::memmem::find(&line, b"\"turn_context\"").is_some() || memchr::memmem::find(&line, b"\"session_meta\"").is_some();
                let is_call = memchr::memmem::find(&line, b"*** ").is_some();
                if !is_ctx && !is_call {
                    continue;
                }
                let Ok(v) = serde_json::from_slice::<Value>(&line) else { continue };
                let ty = v["type"].as_str().unwrap_or("");
                if ty == "turn_context" || ty == "session_meta" {
                    if let Some(c) = v["payload"]["cwd"].as_str() {
                        cwd = c.to_string();
                    }
                    continue;
                }
                let pt = v["payload"]["type"].as_str().unwrap_or("");
                if ty != "response_item" || !matches!(pt, "function_call" | "custom_tool_call" | "local_shell_call") {
                    continue;
                }
                let mut ss = vec![];
                for k in ["input", "arguments", "action"] {
                    strings_in(&v["payload"][k], &mut ss);
                }
                // arguments เป็น JSON ใน string — ข้างในมี "workdir" ก็ใช้แทน cwd
                let mut wd = cwd.clone();
                if let Some(a) = v["payload"]["arguments"].as_str() {
                    if let Ok(av) = serde_json::from_str::<Value>(a) {
                        if let Some(w) = av["workdir"].as_str() {
                            wd = w.to_string();
                        }
                        strings_in(&av, &mut ss);
                    }
                }
                let mut ps = vec![];
                for s in &ss {
                    patch_paths(s, &mut ps);
                }
                for p in ps {
                    if let Some(p) = resolve(ctx, &p, &wd) {
                        out.push(p);
                    }
                }
            }
            _ => return out,
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|p| seen.insert(p2s(p).to_lowercase_if_win()));
    out
}

trait LowerWin {
    fn to_lowercase_if_win(&self) -> String;
}
impl LowerWin for String {
    fn to_lowercase_if_win(&self) -> String {
        if cfg!(windows) {
            self.to_lowercase()
        } else {
            self.clone()
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Dir,
    File,
}

#[derive(Debug, Clone)]
pub struct HItem {
    pub kind: Kind,
    pub path: String,
    /// ไฟล์ของแชทในนี้
    pub files: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Found {
    pub items: Vec<HItem>,
    /// ข้ามเพราะเป็นไฟล์ตั้งค่า/ซ่อน/ระบบ
    pub skip_cfg: usize,
    /// อยู่ในวอลต์แล้ว (หรือเป็นลิงก์เข้าวอลต์)
    pub skip_in: usize,
    /// อยู่นอก ~
    pub skip_out: usize,
    /// ไม่มีไฟล์แล้ว
    pub gone: usize,
}

fn rel_parts(ctx: &Ctx, p: &Path) -> Option<Vec<String>> {
    let h = ctx.home_s();
    let s = p2s(p);
    let sep = if cfg!(windows) { '\\' } else { '/' };
    let pre = format!("{}{}", h.trim_end_matches(sep), sep);
    if !starts_with_ci(&s, &pre) {
        return None;
    }
    Some(s[pre.len()..].split(sep).filter(|x| !x.is_empty()).map(str::to_string).collect())
}

/// ที่อยู่จริง (ตามลิงก์/junction) อยู่ในวอลต์ไหม
fn in_vault(ctx: &Ctx, p: &Path) -> bool {
    let Ok(r) = fs::canonicalize(p) else { return false };
    let r = p2s(&r);
    let r = r.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(r);
    #[cfg(windows)]
    {
        match ctx.vault_letter() {
            Some(vl) => starts_with_ci(&r, &format!("{}:\\", vl)),
            None => false,
        }
    }
    #[cfg(not(windows))]
    {
        let mp = fs::canonicalize(ctx.vault_mp()).map(|x| p2s(&x)).unwrap_or_else(|_| p2s(&ctx.vault_mp()));
        r == mp || r.starts_with(&format!("{}/", mp))
    }
}

fn has_marker(d: &Path) -> bool {
    MARKERS.iter().any(|m| d.join(m).exists())
}

/// ไฟล์ที่แชทสร้าง/แก้ใต้ ~ → รายการให้เลือก (โฟลเดอร์ก่อน แล้วไฟล์เดี่ยว)
pub fn find(ctx: &Ctx, it: &Item) -> Found {
    let mut fd = Found::default();
    // key สายโฟลเดอร์ → (path สาย, ไฟล์ทั้งหมดในสาย)
    let mut groups: BTreeMap<String, (PathBuf, Vec<PathBuf>)> = BTreeMap::new();
    let mut loose: Vec<PathBuf> = vec![];
    for p in raw_touched(ctx, it) {
        let Some(parts) = rel_parts(ctx, &p) else {
            fd.skip_out += 1;
            continue;
        };
        if parts.is_empty() {
            continue;
        }
        let first = &parts[0];
        if first.starts_with('.') || never_dirs().iter().any(|d| eq(d, first)) {
            fd.skip_cfg += 1;
            continue;
        }
        let Ok(md) = fs::symlink_metadata(&p) else {
            fd.gone += 1;
            continue;
        };
        if md.is_dir() {
            continue;
        }
        if md.file_type().is_symlink() || in_vault(ctx, &p) {
            fd.skip_in += 1;
            continue;
        }
        let is_std = std_dirs().iter().any(|d| eq(d, first));
        if parts.len() == 1 || (is_std && parts.len() == 2) {
            loose.push(p);
            continue;
        }
        let depth = if is_std { 2 } else { 1 };
        let mut br = ctx.home.clone();
        for x in &parts[..depth] {
            br.push(x);
        }
        let key = p2s(&br).to_lowercase_if_win();
        groups.entry(key).or_insert_with(|| (br.clone(), vec![])).1.push(p);
    }
    for (_, (br, files)) in groups {
        // โฟลเดอร์ลึกสุดที่ครอบทุกไฟล์ในสาย
        let mut lca: PathBuf = files[0].parent().map(Path::to_path_buf).unwrap_or_else(|| br.clone());
        for f in &files[1..] {
            while !f.starts_with(&lca) && lca.starts_with(&br) && lca != br {
                lca.pop();
            }
        }
        if !lca.starts_with(&br) {
            lca = br.clone();
        }
        // ไฟล์บอกโปรเจกต์อยู่ตรงไหนระหว่าง lca → สาย ใช้อันที่ใกล้ lca ที่สุด
        let mut pick = lca.clone();
        let mut cur = lca.clone();
        loop {
            if has_marker(&cur) {
                pick = cur.clone();
                break;
            }
            if cur == br || !cur.pop() || !cur.starts_with(&br) {
                break;
            }
        }
        fd.items.push(HItem { kind: Kind::Dir, path: p2s(&pick), files: files.iter().map(|f| p2s(f)).collect() });
    }
    for f in loose {
        fd.items.push(HItem { kind: Kind::File, path: p2s(&f), files: vec![p2s(&f)] });
    }
    fd
}

/// <วอลต์>/home-files/<path เดิมเทียบ ~> — มีอยู่แล้วต่อท้าย -2 -3 …
pub fn file_dst(ctx: &Ctx, root: &Path, p: &str) -> PathBuf {
    let parts = rel_parts(ctx, Path::new(p)).unwrap_or_default();
    let mut d = root.join("home-files");
    for x in &parts {
        d.push(x);
    }
    if fs::symlink_metadata(&d).is_err() {
        return d;
    }
    let stem = d.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = d.extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
    let mut m = 2;
    loop {
        let c = d.with_file_name(format!("{}-{}{}", stem, m, ext));
        if fs::symlink_metadata(&c).is_err() {
            return c;
        }
        m += 1;
    }
}

/// path เดิมเทียบ ~ (ใช้ทำที่สำรอง)
pub fn rel_of(ctx: &Ctx, p: &str) -> PathBuf {
    rel_parts(ctx, Path::new(p)).unwrap_or_default().iter().collect()
}

/// เทียบเนื้อไฟล์สองไฟล์ทีละก้อน (ขนาดต้องเท่ากันก่อน)
pub fn same_content(a: &Path, b: &Path) -> bool {
    use std::io::Read;
    let (Ok(ma), Ok(mb)) = (fs::metadata(a), fs::metadata(b)) else { return false };
    if ma.len() != mb.len() {
        return false;
    }
    let (Ok(fa), Ok(fb)) = (fs::File::open(a), fs::File::open(b)) else { return false };
    let (mut ra, mut rb) = (BufReader::with_capacity(1 << 16, fa), BufReader::with_capacity(1 << 16, fb));
    let (mut ba, mut bb) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    loop {
        let na = match ra.read(&mut ba) {
            Ok(n) => n,
            Err(_) => return false,
        };
        if na == 0 {
            // a หมด — b ต้องหมดด้วย
            return matches!(rb.read(&mut bb), Ok(0));
        }
        if rb.read_exact(&mut bb[..na]).is_err() || ba[..na] != bb[..na] {
            return false;
        }
    }
}

/// คำตอบเลือกรายการ: Enter เฉยๆ = ทั้งหมด · n/no = ยกเลิก · "1,3" "1-2" → เลข (1-based)
pub fn pick_items(ans: &str, n: usize) -> Result<Vec<usize>, String> {
    let s = ans.trim();
    if s.is_empty() || ["a", "all", "ทั้งหมด"].iter().any(|x| s.eq_ignore_ascii_case(x)) {
        return Ok((1..=n).collect());
    }
    if ["n", "no", "q"].iter().any(|x| s.eq_ignore_ascii_case(x)) {
        return Err("ยกเลิก — ไม่ได้แตะอะไร".into());
    }
    let s = s.replace(',', " ");
    let mut v = vec![];
    for tok in s.split_whitespace() {
        if let Some((a, b)) = tok.split_once('-') {
            let (Ok(a), Ok(b)) = (a.parse::<usize>(), b.parse::<usize>()) else { return Err(format!("ไม่เข้าใจ \"{}\" — ยกเลิก ไม่ได้แตะอะไร", tok)) };
            v.extend(a..=b);
        } else if let Ok(k) = tok.parse::<usize>() {
            v.push(k);
        } else {
            return Err(format!("ไม่เข้าใจ \"{}\" — ยกเลิก ไม่ได้แตะอะไร", tok));
        }
    }
    for k in &v {
        if *k < 1 || *k > n {
            return Err(format!("ไม่มีเลข {} — ยกเลิก ไม่ได้แตะอะไร", k));
        }
    }
    let mut seen = std::collections::HashSet::new();
    v.retain(|k| seen.insert(*k));
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn patch_escaped() {
        let mut o = vec![];
        patch_paths("const patch = \"*** Begin Patch\\n*** Add File: /Users/x/a.md\\n+hi\\n*** Update File: b/c.js\\n\";", &mut o);
        assert_eq!(o, vec!["/Users/x/a.md", "b/c.js"]);
        let mut o = vec![];
        patch_paths("*** Begin Patch\n*** Update File: z.txt\n*** Move to: y.txt\n", &mut o);
        assert_eq!(o, vec!["z.txt", "y.txt"]);
    }
    #[test]
    fn picks() {
        assert_eq!(pick_items("", 3).unwrap(), vec![1, 2, 3]);
        assert_eq!(pick_items("1,3", 3).unwrap(), vec![1, 3]);
        assert_eq!(pick_items("2-3", 3).unwrap(), vec![2, 3]);
        assert!(pick_items("n", 3).is_err());
        assert!(pick_items("4", 3).is_err());
    }
}
