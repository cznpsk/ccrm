// phase 4: ย้ายโฟลเดอร์โปรเจกต์เข้า/ออกวอลต์ (Ctrl-E popup, project-out, lock-projects) + lock-cleanup
// พอร์ตจากสคริปต์เดิมตรงตัว — mac: _project_move/_project_batch/_project_in/_project_out/_lock_projects/_vault_cleanup
//   Windows: Invoke-ProjectMove/Batch/In/Out, Invoke-LockProjects, Invoke-VaultCleanup (robocopy flag เดิม)
// ทะเบียนเดิม: mac ~/.claude/.ccrm/projects.tsv · Windows <ไดรฟ์>:\ext-links.txt + ~\.claude\.ccrm\projects.tsv
// สำรองเดิม: ~/.ccrm-plain-backup (project-<ชื่อ>.<เวลา>) / <dir>.ccrm-plain-<เวลา> + ext-backups.txt

#[cfg(not(windows))]
pub use mac::{cleanup, lock_projects, project_move, project_out};
#[cfg(windows)]
pub use win::{cleanup, lock_projects, project_move, project_out};

use crate::list::{Item, Tag};
use std::path::PathBuf;

/// แถวจาก fzf → Item ของไฟล์แชท ($2 = ช่อง tag มีไอคอนปน · kimi = โฟลเดอร์ session → state.json)
fn item_of(target: &str, tag_field: &str) -> Item {
    let tag: String = tag_field.chars().filter(|c| c.is_ascii_lowercase()).collect();
    let tag = match tag.as_str() {
        "codex" => Tag::Codex,
        "kimi" => Tag::Kimi,
        "gemini" => Tag::Gemini,
        _ => Tag::Claude,
    };
    let mut f = PathBuf::from(target);
    if tag == Tag::Kimi {
        f = f.join("state.json");
    }
    Item { out: PathBuf::from(target), f, tag, mtime: std::time::SystemTime::now(), bytes: 0 }
}

/// คำตอบ "4" "4,5" "4 5" "4-5" "a" → รายการเลข (ไม่ซ้ำ เรียงตามที่พิมพ์) หรือข้อความยกเลิก
fn pick_numbers(s: &str, n: usize, states: &[&str], all_re: &regex::Regex) -> Result<Vec<usize>, String> {
    let s = s.replace(',', " ");
    let mut nums: Vec<usize> = vec![];
    if all_re.is_match(&s) {
        for (k, st) in states.iter().enumerate().take(n + 1).skip(1) {
            if *st == "ok" {
                nums.push(k);
            }
        }
        if nums.is_empty() {
            return Err("ไม่มีโฟลเดอร์ที่ย้ายเข้าได้ในรายการนี้".into());
        }
        return Ok(nums);
    }
    let range = regex::Regex::new(r"^([0-9]+)-([0-9]+)$").unwrap();
    for tok in s.split_whitespace() {
        if let Some(c) = range.captures(tok) {
            let a: usize = c[1].parse().unwrap_or(0);
            let b: usize = c[2].parse().unwrap_or(0);
            for k in a..=b {
                nums.push(k);
            }
        } else if tok.bytes().all(|b| b.is_ascii_digit()) {
            nums.push(tok.parse().unwrap_or(0));
        } else {
            return Err(format!("ไม่เข้าใจ \"{}\" — ยกเลิก ไม่ได้แตะอะไร", tok));
        }
    }
    for k in &nums {
        if *k < 1 || *k > n {
            return Err(format!("ไม่มีเลข {} — ยกเลิก ไม่ได้แตะอะไร", k));
        }
    }
    if nums.is_empty() {
        return Err("ยกเลิก — ไม่ได้แตะอะไร".into());
    }
    let mut seen = std::collections::HashSet::new();
    nums.retain(|k| seen.insert(*k));
    Ok(nums)
}

fn ts() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
}

// =====================================================================
#[cfg(not(windows))]
pub(crate) mod mac {
    use super::{item_of, pick_numbers, ts};
    use crate::ctx::{p2s, Ctx};
    use crate::list;
    use crate::vault::mac::{proc_lines, tty_line, yes};
    use std::fs;
    use std::io::Write;
    use std::os::unix::fs::{symlink, PermissionsExt};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    const MARKERS: [&str; 21] = [
        ".git", "package.json", "composer.json", "pyproject.toml", "requirements.txt", "setup.py", "go.mod", "Cargo.toml", "pom.xml", "build.gradle", "Gemfile",
        "pubspec.yaml", "deno.json", "Makefile", "CMakeLists.txt", "CLAUDE.md", "AGENTS.md", ".claude", "next.config.js", "vite.config.ts", "tsconfig.json",
    ];
    const B: &str = "\x1b[1m";
    const D: &str = "\x1b[2m";
    const R: &str = "\x1b[31m";
    const G: &str = "\x1b[32m";
    const Y: &str = "\x1b[33m";
    const C: &str = "\x1b[36m";
    const Z: &str = "\x1b[0m";

    // ---------------- popup บนจอแยก (alternate screen) ----------------
    fn tty(s: &str) {
        if let Ok(mut f) = fs::OpenOptions::new().write(true).open("/dev/tty") {
            let _ = f.write_all(s.as_bytes());
        }
    }

    fn ui_w() -> i64 {
        let mut w: i64 = 80;
        if let Ok(f) = fs::File::open("/dev/tty") {
            use std::os::unix::io::AsRawFd;
            let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
            if unsafe { libc::ioctl(f.as_raw_fd(), libc::TIOCGWINSZ, &mut ws) } == 0 && ws.ws_col > 0 {
                w = ws.ws_col as i64;
            }
        }
        w.min(100) - 4
    }

    fn rule(n: i64) -> String {
        "─".repeat(n.max(0) as usize)
    }

    fn ui_open(title: &str) {
        let w = ui_w();
        tty("\x1b[?1049h\x1b[2J\x1b[H\n\n");
        tty(&format!("  {C}╭─ {B}{title}{Z}{C} {}{Z}\n", rule(w - 20)));
        tty(&format!("  {C}│{Z}\n"));
    }

    fn say(t: &str) {
        tty(&format!("  {C}│{Z}  {t}{Z}\n"));
    }

    fn ui_close_prompt() {
        let w = ui_w();
        tty(&format!("  {C}│{Z}\n  {C}╰{}{Z}\n", rule(w - 2)));
        tty(&format!("\n  {D}กด Enter เพื่อกลับไปที่รายการ{Z} "));
        let _ = tty_line();
        tty("\x1b[?1049l");
    }

    fn ask_line(q: &str) -> String {
        tty(&format!("  {C}│{Z}\n  {C}│{Z}  {Y}{q}{Z}"));
        tty_line()
    }

    fn ask_y(q: &str) -> bool {
        yes(&ask_line(q))
    }

    // ---------------- เครื่องมือ ----------------
    fn mp(ctx: &Ctx) -> String {
        p2s(&ctx.vault_mp())
    }

    fn proj_dir(ctx: &Ctx) -> String {
        format!("{}/projects-code", mp(ctx))
    }

    fn proj_list(ctx: &Ctx) -> PathBuf {
        ctx.vault_mp().join(".ccrm/projects.tsv")
    }

    fn t(ctx: &Ctx, p: &str) -> String {
        ctx.show_p(p)
    }

    /// cd -P "$d" && pwd — ว่าง = เข้าไม่ได้
    fn real(d: &str) -> String {
        fs::canonicalize(d).ok().filter(|p| p.is_dir()).map(|p| p2s(&p)).unwrap_or_default()
    }

    fn is_link(p: &str) -> bool {
        fs::symlink_metadata(p).map(|m| m.file_type().is_symlink()).unwrap_or(false)
    }

    fn readlink(p: &str) -> String {
        fs::read_link(p).map(|t| p2s(&t)).unwrap_or_default()
    }

    /// _tree_sig: จำนวนไฟล์ + ไบต์รวม (find -type f ไม่ตามลิงก์)
    pub(crate) fn tree_sig(p: &str) -> (u64, u64) {
        fn walk(p: &Path, n: &mut u64, s: &mut u64) {
            let Ok(m) = fs::symlink_metadata(p) else { return };
            if m.file_type().is_file() {
                *n += 1;
                *s += m.len();
            } else if m.file_type().is_dir() {
                if let Ok(rd) = fs::read_dir(p) {
                    for e in rd.flatten() {
                        walk(&e.path(), n, s);
                    }
                }
            }
        }
        let (mut n, mut s) = (0, 0);
        walk(Path::new(p), &mut n, &mut s);
        (n, s)
    }

    /// du -sk
    pub(crate) fn du_k(p: &str) -> u64 {
        let o = Command::new("du").args(["-sk", p]).stderr(Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        o.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0)
    }

    /// du -sh | cut -f1 (กว้าง 4 ชิดขวาแบบ du ของ mac)
    fn du_h(p: &str) -> String {
        format!("{:>4}", list::du_h(Path::new(p)))
    }

    /// df -k → ที่ว่าง (KB)
    pub(crate) fn df_k(p: &Path) -> u64 {
        let c = std::ffi::CString::new(p2s(p)).unwrap_or_default();
        let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
            return 0;
        }
        (s.f_bavail as u64) * (s.f_frsize as u64) / 1024
    }

    fn run_ok(cmd: &str, args: &[&str]) -> bool {
        Command::new(cmd).args(args).stdout(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
    }

    fn rm_rf(p: &str) {
        let _ = Command::new("rm").args(["-rf", p]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }

    // ---------------- สถานะโฟลเดอร์ ----------------
    /// โฟลเดอร์ใหญ่/ของระบบ — ห้ามย้ายทั้งก้อน (ย้ายได้แค่โฟลเดอร์ย่อยที่เป็นโปรเจกต์)
    fn denied(ctx: &Ctx, p: &str) -> bool {
        let h = ctx.home_s();
        let fixed = [
            "/", "/Users", "/Users/Shared", "/Volumes", "/Applications", "/System", "/Library", "/private", "/private/tmp", "/private/var", "/tmp", "/var", "/usr", "/opt", "/bin", "/sbin", "/etc",
            "/cores",
        ];
        if fixed.contains(&p) {
            return true;
        }
        for d in ["", "/Desktop", "/Documents", "/Downloads", "/Pictures", "/Music", "/Movies", "/Public", "/Library", "/Applications", "/Sites", "/Dropbox", "/Google Drive", "/OneDrive"] {
            if p == format!("{}{}", h, d) {
                return true;
            }
        }
        if let Some(r) = p.strip_prefix("/Volumes/") {
            if !r.contains('/') {
                return true; // รากดิสก์ภายนอก
            }
        }
        if p.starts_with(&format!("{}/Library/", h)) || p.starts_with(&format!("{}/.", h)) {
            return true; // ~/Library ทั้งหมด, โฟลเดอร์ซ่อนใน home
        }
        // ครอบของสำคัญไว้ข้างใน (home, วอลต์)
        let pp = format!("{}/", p);
        format!("{}/", h).starts_with(&pp) || format!("{}/", mp(ctx)).starts_with(&pp)
    }

    /// ลิงก์ $p → $dst ย้ายคืนได้ไหม: ปลายทางในวอลต์ และ (อยู่ใน projects-code หรือจดคู่นี้ไว้ใน projects.tsv)
    fn restorable(ctx: &Ctx, p: &str, dst: &str) -> bool {
        if !(dst.starts_with(&format!("{}/", mp(ctx))) && Path::new(dst).is_dir()) {
            return false;
        }
        if dst.starts_with(&format!("{}/", proj_dir(ctx))) {
            return true;
        }
        let line = format!("{}\t{}", p, dst);
        list::read_lines(&proj_list(ctx)).contains(&line)
    }

    /// out=ย้ายคืนได้ in=อยู่ในวอลต์แล้ว deny gone ok
    fn state(ctx: &Ctx, d: &str) -> &'static str {
        if fs::symlink_metadata(d).is_err() {
            return "gone";
        }
        let rp = real(d);
        if is_link(d) && restorable(ctx, d, &readlink(d)) {
            return "out";
        }
        let m = mp(ctx);
        if rp == m || rp.starts_with(&format!("{}/", m)) {
            return "in";
        }
        if denied(ctx, &rp) {
            return "deny";
        }
        "ok"
    }

    fn ppid_of(p: u32) -> String {
        crate::vault::mac::out("ps", &["-o", "ppid=", "-p", &p.to_string()]).trim().to_string()
    }

    /// _proj_busy: pid ที่เปิดไฟล์/อยู่ในโฟลเดอร์ ไม่นับตัวเอง + shell ที่ fzf เรียก + fzf
    fn busy(p: &str) -> Vec<i32> {
        let me = std::process::id();
        let pp = unsafe { libc::getppid() } as u32;
        let skip = [me.to_string(), pp.to_string(), ppid_of(pp)];
        let mut v: Vec<i32> = crate::vault::mac::out("lsof", &["-t", "+D", p])
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !skip.iter().any(|s| s == l))
            .filter_map(|l| l.parse().ok())
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    fn record(ctx: &Ctx, add: bool, p: &str, dst: &str) {
        let f = proj_list(ctx);
        if let Some(d) = f.parent() {
            let _ = fs::create_dir_all(d);
        }
        let needle = format!("{}\t", p);
        let mut keep: Vec<String> = list::read_lines(&f).into_iter().filter(|l| !l.contains(&needle)).collect();
        if add {
            keep.push(format!("{}\t{}", p, dst));
        }
        let mut s = keep.join("\n");
        if !keep.is_empty() {
            s.push('\n');
        }
        let _ = fs::write(&f, s);
    }

    fn mkdir_bk(ctx: &Ctx) -> PathBuf {
        let bk = ctx.home.join(".ccrm-plain-backup");
        let _ = fs::create_dir_all(&bk);
        let _ = fs::set_permissions(&bk, fs::Permissions::from_mode(0o700));
        bk
    }

    // ---------------- เข้า ----------------
    /// mode: "" = ถามเอง · check = ตรวจ+สรุปบรรทัดเดียว · go = ย้ายเลย (ยืนยันรวมแล้ว)
    /// out_say = ข้อความไปทาง popup (say) หรือ stdout (lock-projects ใช้ say เหมือนกันผ่าน /dev/tty)
    fn project_in(ctx: &Ctx, cw: &str, mode: &str) -> bool {
        if is_link(cw) {
            say(&format!("{} เป็นลิงก์ไปที่อื่น — ย้ายโฟลเดอร์ปลายทางเองแทน", cw));
            return false;
        }
        let p = real(cw);
        let found = MARKERS.iter().find(|m| fs::symlink_metadata(format!("{}/{}", p, m)).is_ok() && Path::new(&format!("{}/{}", p, m)).exists());
        if mode.is_empty() {
            say("กำลังตรวจขนาด ...");
        }
        let sig = tree_sig(&p);
        let n = sig.0;
        let kb = du_k(&p);
        let vfree = df_k(&ctx.vault_mp());
        if kb + 524288 > vfree {
            say(&format!("{R}⛔ ที่ว่างในวอลต์ไม่พอ: ต้องใช้ {} MB แต่ว่าง {} MB (ต้องเหลือเผื่อ 512 MB)", kb / 1024, vfree / 1024));
            return false;
        }
        let b = busy(&p);
        if !b.is_empty() {
            say(&format!("{R}⛔ มีโปรแกรมเปิดไฟล์/อยู่ในโฟลเดอร์นี้ — ปิดหรือ cd ออกก่อน:"));
            for l in proc_lines(&b) {
                say(&format!("   {D}{}", l));
            }
            return false;
        }
        let name = Path::new(&p).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let pd = proj_dir(ctx);
        let mut dst = format!("{}/{}", pd, name);
        let mut m = 2;
        while fs::symlink_metadata(&dst).is_ok() {
            dst = format!("{}/{}-{}", pd, name, m);
            m += 1;
        }
        let bk = p2s(&ctx.home.join(".ccrm-plain-backup").join(format!("project-{}.{}", name, ts())));
        if mode == "check" {
            say(&format!(" • {}  →  {}   {D}({}, {} ไฟล์){Z}", t(ctx, &p), t(ctx, &dst), du_h(&p), n));
            if found.is_none() {
                say(&format!("   {Y}⚠ ไม่เจอไฟล์ที่บอกว่าเป็นโปรเจกต์ (.git, package.json ฯลฯ){Z}"));
            }
            if kb > 5242880 {
                say(&format!("   {Y}⚠ ใหญ่เกิน 5 GB — ใช้เวลาคัดลอกนาน{Z}"));
            }
            return true;
        }
        if mode != "go" {
            say(&format!("{B}ย้ายโฟลเดอร์โปรเจกต์เข้าวอลต์ (เข้ารหัส){Z}"));
            say("");
            say(&format!("  จาก:  {}   ({}, {} ไฟล์)", t(ctx, &p), du_h(&p), n));
            say(&format!("  ไป:   {}   (ในวอลต์)", t(ctx, &dst)));
            if found.is_none() {
                say(&format!("  {Y}⚠ ไม่เจอไฟล์ที่บอกว่าเป็นโปรเจกต์ (.git, package.json ฯลฯ) — แน่ใจนะว่าเป็นโฟลเดอร์โปรเจกต์"));
            }
            if kb > 5242880 {
                say(&format!("  {Y}⚠ ใหญ่เกิน 5 GB — ใช้เวลาคัดลอกนาน"));
            }
            say("  ผลลัพธ์:");
            say(&format!("   • ที่เดิม ({}) กลายเป็นลิงก์ชี้เข้าวอลต์ — path เดิมใช้ได้เหมือนเดิม (VS Code, terminal, resume แชท)", t(ctx, &p)));
            say("   • ตอนล็อก เปิดโฟลเดอร์นี้ไม่ได้ (Finder / VS Code / AI ทุกตัว)");
            say("   • แถวแชทที่ใช้โฟลเดอร์นี้จะขึ้น 🔒📁");
            say(&format!("   • ของเดิมเก็บสำรองไว้ที่ {} (ไม่เข้ารหัส) จนกว่าจะสั่ง ccrm lock-cleanup", t(ctx, &bk)));
            say("   • ลืมรหัส + lock-reset = โค้ดชุดนี้เปิดไม่ได้ด้วย (ถ้ายังไม่ cleanup ยังกู้จากสำรองได้)");
            say(&format!("  ย้ายคืนได้: กด Ctrl-E ที่แถวนี้อีกครั้ง (หรือ ccrm project-out \"{}\")", t(ctx, &p)));
            if !ask_y("ย้ายเลยไหม? พิมพ์ y แล้วกด Enter (กด Enter เฉยๆ = ยกเลิก): ") {
                say("ยกเลิก — ไม่ได้แตะอะไร");
                return false;
            }
            if found.is_none() && !ask_y("ยืนยันอีกครั้ง (ไม่เจอไฟล์โปรเจกต์) พิมพ์ y: ") {
                say("ยกเลิก — ไม่ได้แตะอะไร");
                return false;
            }
        }
        let _ = fs::create_dir_all(&pd);
        mkdir_bk(ctx);
        say("คัดลอก ...");
        if !run_ok("ditto", &[&p, &dst]) {
            rm_rf(&dst);
            say(&format!("{R}✗ คัดลอกไม่สำเร็จ — ของเดิมไม่ถูกแตะ"));
            return false;
        }
        if tree_sig(&dst) != sig {
            rm_rf(&dst);
            say(&format!("{R}✗ คัดลอกไม่ครบ — ของเดิมไม่ถูกแตะ"));
            return false;
        }
        if !run_ok("mv", &[&p, &bk]) {
            rm_rf(&dst);
            say(&format!("{R}✗ ย้ายของเดิมไปสำรองไม่ได้ — ของเดิมไม่ถูกแตะ"));
            return false;
        }
        if symlink(&dst, &p).is_err() {
            run_ok("mv", &[&bk, &p]);
            rm_rf(&dst);
            say(&format!("{R}✗ สร้างลิงก์ไม่ได้ — คืนของเดิมแล้ว"));
            return false;
        }
        record(ctx, true, &p, &dst);
        say(&format!("{G}✓ ย้ายแล้ว — {} → {} ({} ไฟล์)", t(ctx, &p), t(ctx, &dst), n));
        true
    }

    // ---------------- ออก ----------------
    fn out_impl(ctx: &Ctx, p0: &str) -> bool {
        let mut p = p0.strip_suffix('/').unwrap_or(p0).to_string();
        if let Some(r) = p.strip_prefix("~/") {
            p = format!("{}/{}", ctx.home_s(), r);
        }
        if !ctx.vault_mounted() {
            say("ปลดล็อกวอลต์ก่อน");
            return false;
        }
        if !is_link(&p) {
            say(&format!("{} ไม่ได้เป็นลิงก์เข้าวอลต์ — ไม่มีอะไรต้องย้ายคืน", t(ctx, &p)));
            return false;
        }
        let dst = readlink(&p);
        if !restorable(ctx, &p, &dst) {
            say(&format!("{} ไม่ได้ย้ายเข้าผ่าน ccrm (ไม่มีในทะเบียน) — ไม่แตะ", t(ctx, &p)));
            return false;
        }
        let b = busy(&dst);
        if !b.is_empty() {
            say(&format!("{R}⛔ มีโปรแกรมเปิดไฟล์/อยู่ในโฟลเดอร์นี้ — ปิดหรือ cd ออกก่อน:"));
            for l in proc_lines(&b) {
                say(&format!("   {D}{}", l));
            }
            return false;
        }
        let sig = tree_sig(&dst);
        let n = sig.0;
        say(&format!("{B}ย้ายโฟลเดอร์โปรเจกต์ออกจากวอลต์ (กลับไปไม่เข้ารหัส){Z}"));
        say("");
        say(&format!("  จาก:  {}   ({}, {} ไฟล์ ในวอลต์)", t(ctx, &dst), du_h(&dst), n));
        say(&format!("  ไป:   {}   (โฟลเดอร์จริงที่เดิม)", t(ctx, &p)));
        say("  ผลลัพธ์:");
        say("   • ไฟล์กลับไปอยู่ที่เดิมแบบไม่เข้ารหัส เปิดได้แม้ตอนล็อก");
        say("   • สำเนาในวอลต์ถูกลบหลังคัดลอกครบ");
        say("   • แถวแชทจะเหลือแค่ 🔒 (ไม่มี 📁)");
        say("  ย้ายเข้าใหม่ได้: กด Ctrl-E อีกครั้ง");
        if !ask_y("ย้ายคืนเลยไหม? พิมพ์ y แล้วกด Enter (กด Enter เฉยๆ = ยกเลิก): ") {
            say("ยกเลิก — ไม่ได้แตะอะไร");
            return false;
        }
        let _ = fs::remove_file(&p);
        say("คัดลอก ...");
        if !run_ok("ditto", &[&dst, &p]) || tree_sig(&p) != sig {
            rm_rf(&p);
            let _ = symlink(&dst, &p);
            say(&format!("{R}✗ คัดลอกกลับไม่ครบ — คืนเป็นลิงก์เหมือนเดิม ข้อมูลในวอลต์ไม่ถูกแตะ"));
            return false;
        }
        rm_rf(&dst);
        record(ctx, false, &p, "");
        say(&format!("{G}✓ ย้ายคืนแล้ว — {} ({} ไฟล์)", t(ctx, &p), n));
        true
    }

    // ---------------- Ctrl-E ----------------
    fn batch(ctx: &Ctx, nums: &[usize], sel: &[String], states: &[&str]) -> bool {
        say("");
        say(&format!("{B}ย้ายโฟลเดอร์โปรเจกต์เข้าวอลต์ (เข้ารหัส) — หลายโฟลเดอร์{Z}"));
        say("");
        let mut go = vec![];
        for &k in nums {
            let d = &sel[k];
            match states[k] {
                "ok" => {
                    if project_in(ctx, d, "check") {
                        go.push(k);
                    }
                }
                "out" => say(&format!(" • {D}{} — ย้ายเข้าแล้ว ข้าม (ย้ายคืนให้เลือกทีละอัน){Z}", t(ctx, d))),
                "in" => say(&format!(" • {D}{} — อยู่ในวอลต์อยู่แล้ว ข้าม{Z}", t(ctx, d))),
                "deny" => say(&format!(" • {R}{} — ⛔ โฟลเดอร์ใหญ่/ระบบ ข้าม{Z}", t(ctx, d))),
                _ => say(&format!(" • {D}{} — ไม่มีแล้ว ข้าม{Z}", t(ctx, d))),
            }
        }
        let ok_n = go.len();
        if ok_n == 0 {
            say("");
            say("ไม่มีโฟลเดอร์ที่ย้ายได้ — ไม่ได้แตะอะไร");
            return false;
        }
        say("");
        say("  ผลลัพธ์ (ทุกโฟลเดอร์ข้างบน):");
        say("   • ที่เดิมกลายเป็นลิงก์ชี้เข้าวอลต์ — path เดิมใช้ได้เหมือนเดิม (VS Code, terminal, resume แชท)");
        say("   • ตอนล็อก เปิดโฟลเดอร์พวกนี้ไม่ได้ (Finder / VS Code / AI ทุกตัว)");
        say("   • ของเดิมเก็บสำรองไว้ที่ ~/.ccrm-plain-backup (ไม่เข้ารหัส) จนกว่าจะสั่ง ccrm lock-cleanup");
        say("   • ลืมรหัส + lock-reset = โค้ดพวกนี้เปิดไม่ได้ด้วย (ถ้ายังไม่ cleanup ยังกู้จากสำรองได้)");
        say("  ย้ายคืนได้ทีละโฟลเดอร์: กด Ctrl-E แล้วเลือกโฟลเดอร์ที่ขึ้นว่า \"ย้ายคืนได้\"");
        if !ask_y(&format!("ย้ายทั้ง {} โฟลเดอร์เลยไหม? พิมพ์ y แล้วกด Enter (กด Enter เฉยๆ = ยกเลิก): ", ok_n)) {
            say("ยกเลิก — ไม่ได้แตะอะไร");
            return false;
        }
        let mut done = 0;
        for k in go {
            let d = &sel[k];
            // ย้ายตัวแม่ไปแล้ว ตัวลูกจะกลายเป็นอยู่ในวอลต์ — เช็คสถานะใหม่ก่อนทุกอัน
            if state(ctx, d) != "ok" {
                say(&format!(" • {D}{} — ย้ายไปพร้อมโฟลเดอร์แม่แล้ว{Z}", t(ctx, d)));
                done += 1;
                continue;
            }
            say("");
            say(&format!("{B}{}{Z}", t(ctx, d)));
            if project_in(ctx, d, "go") {
                done += 1;
            }
        }
        say("");
        if done == ok_n {
            say(&format!("{G}✓ เสร็จครบ {} โฟลเดอร์{Z}", done));
        } else {
            say(&format!("{Y}⚠ สำเร็จ {} จาก {} โฟลเดอร์ (ดูข้อความข้างบน){Z}", done, ok_n));
        }
        true
    }

    fn move_impl(ctx: &Ctx, target: &str, tag_field: &str) -> bool {
        let it = item_of(target, tag_field);
        if !ctx.vault_configured() || !ctx.vault_mounted() {
            say("ต้องตั้งค่าล็อกและปลดล็อกอยู่ก่อน (ccrm lock-setup / ccrm unlock)");
            return false;
        }
        say(&format!("{D}กำลังดูว่าแชทนี้ทำงานในโฟลเดอร์ไหนบ้าง ...{Z}"));
        let list: Vec<(usize, String)> = list::cwds_of(ctx, &it).into_iter().take(6).collect();
        if list.is_empty() {
            return home_flow(ctx, &it);
        }
        say("");
        say(&format!("{B}โฟลเดอร์ที่แชทนี้ใช้ทำงาน{Z}"));
        say("");
        let mut sel = vec![String::new()];
        let mut states = vec![""];
        for (i, (c, d)) in list.iter().enumerate() {
            let st = state(ctx, d);
            sel.push(d.clone());
            states.push(st);
            let txt = match st {
                "ok" => format!("{G}ย้ายเข้าวอลต์ได้{Z}"),
                "out" => format!("🔒 ย้ายเข้าวอลต์แล้ว {G}(ย้ายคืนได้){Z}"),
                "in" => "🔒 อยู่ในวอลต์อยู่แล้ว".to_string(),
                "deny" => format!("{R}⛔ โฟลเดอร์ใหญ่/ระบบ ห้ามย้าย{Z}"),
                _ => format!("{D}ไม่มีโฟลเดอร์นี้แล้ว{Z}"),
            };
            say(&format!(" {B}{}.{Z} {}", i + 1, t(ctx, d)));
            say(&format!("      {D}ใช้ {} ครั้ง ·{Z} {}", c, txt));
        }
        let n = list.len();
        let pick = ask_line("เลือกเลข เช่น 4 · 4,5 · 4-5 · a = ทุกอันที่ย้ายได้ (Enter เฉยๆ = ยกเลิก): ");
        let all = regex::Regex::new(r"^[[:space:]]*([Aa]|all|ทั้งหมด)[[:space:]]*$").unwrap();
        let nums = match pick_numbers(&pick, n, &states, &all) {
            Ok(v) => v,
            Err(e) => {
                say(&e);
                return false;
            }
        };
        if nums.len() > 1 {
            return batch(ctx, &nums, &sel, &states);
        }
        let k = nums[0];
        let d = &sel[k];
        say("");
        match states[k] {
            "out" => out_impl(ctx, d),
            "in" => {
                say(&format!("🔒 {} อยู่ในวอลต์อยู่แล้ว (ไม่ได้ย้ายผ่าน Ctrl-E เลยไม่มีลิงก์ให้ย้ายคืน)", t(ctx, d)));
                true
            }
            "deny" => {
                say(&format!("{R}⛔ {} เป็นโฟลเดอร์ใหญ่/โฟลเดอร์ระบบ — ย้ายได้แค่โฟลเดอร์โปรเจกต์{Z}", t(ctx, d)));
                false
            }
            "gone" => {
                say(&format!("ไม่พบโฟลเดอร์ {} แล้ว (ถูกลบหรือย้ายไป)", t(ctx, d)));
                false
            }
            _ => project_in(ctx, d, ""),
        }
    }

    // ---------------- แชทที่ทำงานแค่ใน ~ : ย้ายเฉพาะไฟล์ที่แชทสร้าง/แก้ ----------------
    fn busy_file(p: &str) -> Vec<i32> {
        let me = std::process::id();
        let pp = unsafe { libc::getppid() } as u32;
        let skip = [me.to_string(), pp.to_string(), ppid_of(pp)];
        let mut v: Vec<i32> =
            crate::vault::mac::out("lsof", &["-t", p]).lines().map(str::trim).filter(|l| !l.is_empty() && !skip.iter().any(|s| s == l)).filter_map(|l| l.parse().ok()).collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    fn file_size(p: &str) -> u64 {
        fs::metadata(p).map(|m| m.len()).unwrap_or(0)
    }

    /// ไฟล์เดี่ยว → <วอลต์>/home-files/<path เดิม> · คัดลอก → เทียบเนื้อไฟล์ → ของเดิมไปสำรอง → ลิงก์ที่เดิม
    fn file_in(ctx: &Ctx, p: &str, stamp: &str) -> bool {
        let b = busy_file(p);
        if !b.is_empty() {
            say(&format!("{R}⛔ {} — มีโปรแกรมเปิดไฟล์นี้อยู่ ปิดก่อนแล้วลองใหม่:{Z}", t(ctx, p)));
            for l in proc_lines(&b) {
                say(&format!("   {D}{}", l));
            }
            return false;
        }
        let dst = crate::homefiles::file_dst(ctx, &ctx.vault_mp(), p);
        let ds = p2s(&dst);
        if let Some(d) = dst.parent() {
            let _ = fs::create_dir_all(d);
        }
        if !run_ok("ditto", &[p, &ds]) || !crate::homefiles::same_content(Path::new(p), &dst) {
            let _ = fs::remove_file(&dst);
            say(&format!("{R}✗ {} — คัดลอกไม่ครบ ของเดิมไม่ถูกแตะ{Z}", t(ctx, p)));
            return false;
        }
        let bk = mkdir_bk(ctx).join(format!("home-files.{}", stamp)).join(crate::homefiles::rel_of(ctx, p));
        if let Some(d) = bk.parent() {
            let _ = fs::create_dir_all(d);
        }
        if fs::rename(p, &bk).is_err() {
            let _ = fs::remove_file(&dst);
            say(&format!("{R}✗ {} — ย้ายของเดิมไปสำรองไม่ได้ ของเดิมไม่ถูกแตะ{Z}", t(ctx, p)));
            return false;
        }
        if symlink(&dst, p).is_err() {
            let _ = fs::rename(&bk, p);
            let _ = fs::remove_file(&dst);
            say(&format!("{R}✗ {} — สร้างลิงก์ไม่ได้ คืนของเดิมแล้ว{Z}", t(ctx, p)));
            return false;
        }
        list::append(&ctx.vault_mp().join(".ccrm/home-files.tsv"), &format!("{}\t{}", p, ds));
        say(&format!("{G}✓ {} → {}{Z}", t(ctx, p), t(ctx, &ds)));
        true
    }

    fn home_flow(ctx: &Ctx, it: &crate::list::Item) -> bool {
        use crate::homefiles::{self, Kind};
        say("");
        say(&format!("📂 แชทนี้ทำงานแค่ใน ~ ({})", ctx.home_s()));
        say(&format!("{D}~ ทั้งก้อนย้ายไม่ได้ — กำลังหาไฟล์ที่แชทนี้สร้าง/แก้ ...{Z}"));
        let fd = homefiles::find(ctx, it);
        // โฟลเดอร์ที่ย้ายไม่ได้ (ระบบ/ใหญ่) → แตกเป็นไฟล์เดี่ยว · อยู่ในวอลต์แล้ว → นับข้าม
        let mut items: Vec<homefiles::HItem> = vec![];
        let mut skip_in = fd.skip_in;
        for x in fd.items {
            if x.kind == Kind::Dir {
                match state(ctx, &x.path) {
                    "ok" => items.push(x),
                    "in" | "out" => skip_in += x.files.len(),
                    "deny" => items.extend(x.files.iter().map(|f| homefiles::HItem { kind: Kind::File, path: f.clone(), files: vec![f.clone()] })),
                    _ => {}
                }
            } else {
                items.push(x);
            }
        }
        let mut skips = vec![];
        if fd.skip_cfg > 0 {
            skips.push(format!("{} ไฟล์ตั้งค่า/ซ่อน (~/.xxx, Library)", fd.skip_cfg));
        }
        if skip_in > 0 {
            skips.push(format!("{} อยู่ในวอลต์แล้ว", skip_in));
        }
        if fd.skip_out > 0 {
            skips.push(format!("{} อยู่นอก ~", fd.skip_out));
        }
        if fd.gone > 0 {
            skips.push(format!("{} ไม่มีแล้ว", fd.gone));
        }
        say("");
        if items.is_empty() {
            say("ไม่เจอไฟล์ที่แชทนี้สร้าง/แก้ไว้ใต้ ~ ที่ย้ายได้ — ไม่ได้แตะอะไร");
            if !skips.is_empty() {
                say(&format!("{D}ข้าม: {}{Z}", skips.join(" · ")));
            }
            say(&format!("   {D}แชทใหม่: cd เข้าโฟลเดอร์โปรเจกต์ก่อน แล้วค่อยเริ่มแชท — ย้ายทั้งโฟลเดอร์ได้{Z}"));
            return false;
        }
        say(&format!("{B}ไฟล์ที่แชทนี้สร้าง/แก้ไว้ใต้ ~{Z}"));
        say("");
        let mut tot_k: u64 = 0;
        for (i, x) in items.iter().enumerate() {
            if x.kind == Kind::Dir {
                let k = du_k(&x.path);
                tot_k += k;
                say(&format!(" {B}{}.{Z} 📁 {}   {D}ทั้งโฟลเดอร์ · {} · แชทแก้ {} ไฟล์{Z}", i + 1, t(ctx, &x.path), du_h(&x.path).trim(), x.files.len()));
            } else {
                tot_k += file_size(&x.path) / 1024 + 1;
                say(&format!(" {B}{}.{Z} 📄 {}   {D}{}{Z}", i + 1, t(ctx, &x.path), list::humanize(file_size(&x.path))));
            }
        }
        if !skips.is_empty() {
            say(&format!(" {D}ข้าม: {}{Z}", skips.join(" · ")));
        }
        say("");
        say("  ผลลัพธ์:");
        say("   • 📁 ย้ายทั้งโฟลเดอร์ — ที่เดิมกลายเป็นลิงก์ชี้เข้าวอลต์ path เดิมใช้ได้เหมือนเดิม");
        say(&format!("   • 📄 ย้ายไป {}/home-files/… — ที่เดิมกลายเป็นลิงก์ path เดิมใช้ได้เหมือนเดิม", t(ctx, &mp(ctx))));
        say("   • ตอนล็อก เปิดไฟล์พวกนี้ไม่ได้ (Finder / VS Code / AI ทุกตัว)");
        say("   • ของเดิมเก็บสำรองไว้ที่ ~/.ccrm-plain-backup (ไม่เข้ารหัส) จนกว่าจะสั่ง ccrm lock-cleanup");
        let ans = ask_line("เลือก: Enter = ทั้งหมด · เลข เช่น 1,3 · 1-2 · n = ยกเลิก: ");
        let nums = match homefiles::pick_items(&ans, items.len()) {
            Ok(v) => v,
            Err(e) => {
                say(&e);
                return false;
            }
        };
        let vfree = df_k(&ctx.vault_mp());
        if tot_k + 524288 > vfree {
            say(&format!("{R}⛔ ที่ว่างในวอลต์ไม่พอ: ต้องใช้ {} MB แต่ว่าง {} MB (ต้องเหลือเผื่อ 512 MB){Z}", tot_k / 1024, vfree / 1024));
            return false;
        }
        if !ask_y(&format!("ย้าย {} รายการเข้าวอลต์เลยไหม? พิมพ์ y แล้วกด Enter (กด Enter เฉยๆ = ยกเลิก): ", nums.len())) {
            say("ยกเลิก — ไม่ได้แตะอะไร");
            return false;
        }
        let stamp = ts();
        let mut done = 0;
        for &k in &nums {
            let x = &items[k - 1];
            say("");
            let ok = if x.kind == Kind::Dir {
                say(&format!("{B}{}{Z}", t(ctx, &x.path)));
                state(ctx, &x.path) == "ok" && project_in(ctx, &x.path, "go")
            } else {
                file_in(ctx, &x.path, &stamp)
            };
            if ok {
                done += 1;
            }
        }
        say("");
        if done == nums.len() {
            say(&format!("{G}✓ เสร็จครบ {} รายการ{Z}", done));
        } else {
            say(&format!("{Y}⚠ สำเร็จ {} จาก {} รายการ (ดูข้อความข้างบน){Z}", done, nums.len()));
        }
        done > 0
    }

    /// ccrm project-move <แถว> <tag> — เรียกจาก Ctrl-E ใน fzf (popup จอแยก ค้างข้อความไว้ให้อ่าน)
    pub fn project_move(ctx: &Ctx, target: &str, tag: &str) -> i32 {
        ui_open("📁 Ctrl-E · ย้ายโปรเจกต์");
        let ok = move_impl(ctx, target, tag);
        ui_close_prompt();
        if ok {
            0
        } else {
            1
        }
    }

    pub fn project_out(ctx: &Ctx, p: &str) -> i32 {
        ui_open("📂 ย้ายโปรเจกต์ออกจากวอลต์");
        let ok = out_impl(ctx, p);
        ui_close_prompt();
        if ok {
            0
        } else {
            1
        }
    }

    // ---------------- ccrm lock-projects ----------------
    fn lp_flush() {
        let _ = std::io::stdout().flush();
    }

    pub fn lock_projects(ctx: &Ctx, extra: &[String]) -> i32 {
        if std::env::var_os("CLAUDECODE").map(|v| !v.is_empty()).unwrap_or(false) {
            println!("รันจาก terminal ปกติ — ห้ามรันจากใน Claude Code");
            return 1;
        }
        if !ctx.vault_configured() {
            println!("ยังไม่ได้ตั้งค่าล็อก — พิมพ์ ccrm lock-setup ก่อน");
            return 1;
        }
        if !ctx.vault_mounted() {
            println!("วอลต์ล็อกอยู่ — สั่ง ccrm unlock ก่อน");
            return 1;
        }
        let cwd_path = ctx.vault_mp().join(".ccrm/cwd4.tsv");
        if let Some(d) = cwd_path.parent() {
            let _ = fs::create_dir_all(d);
        }
        println!("กำลังหาโฟลเดอร์ที่แชททุกตัวใช้ทำงาน ...");
        lp_flush();
        let mut cache = list::CwdCache::load(cwd_path);
        // โฟลเดอร์หลักของแต่ละแชท (cache เดียวกับรายการ ccrm) → นับจำนวนแชท เรียงตาม path (sort | uniq -c)
        let mut cnt: std::collections::BTreeMap<Vec<u8>, (usize, String)> = std::collections::BTreeMap::new();
        for it in list::collect(ctx) {
            let cw = cache.get(ctx, &it);
            if cw.is_empty() || cw == "-" {
                continue;
            }
            let cw = cw.strip_suffix('/').unwrap_or(&cw).to_string();
            cnt.entry(cw.as_bytes().to_vec()).or_insert((0, cw)).0 += 1;
        }
        let mut cands: Vec<(usize, String)> = cnt.into_values().collect();
        // path ที่สั่งเพิ่มเอง — นับเป็น 0 แชท
        let cwd = std::env::current_dir().map(|p| p2s(&p)).unwrap_or_default();
        for a in extra {
            let mut a = a.clone();
            if let Some(r) = a.strip_prefix("~/") {
                a = format!("{}/{}", ctx.home_s(), r);
            }
            if !a.starts_with('/') {
                a = format!("{}/{}", cwd, a);
            }
            let a = a.strip_suffix('/').map(str::to_string).unwrap_or(a);
            if !Path::new(&a).is_dir() {
                println!("  ! ไม่มีโฟลเดอร์ {} — ข้าม", a);
                continue;
            }
            if !cands.iter().any(|(_, d)| *d == a) {
                cands.push((0, a));
            }
        }
        println!("กำลังตรวจขนาดแต่ละโฟลเดอร์ ...");
        lp_flush();
        let mut rows = String::new();
        for (c, d) in &cands {
            if d.is_empty() || state(ctx, d) != "ok" || is_link(d) {
                continue;
            }
            let kb = du_k(d);
            let n = tree_sig(d).0;
            rows.push_str(&format!("{}\t{}\t{:>7}  {:>7} ไฟล์  {:>3} แชท   {}\n", d, kb, du_h(d), n, c, t(ctx, d)));
        }
        if rows.is_empty() {
            println!("ไม่มีโฟลเดอร์ที่ย้ายเข้าวอลต์ได้ (อยู่ในวอลต์แล้ว / เป็นโฟลเดอร์ระบบ / ไม่มีแล้ว)");
            println!("เพิ่มโฟลเดอร์เอง: ccrm lock-projects ~/path/โปรเจกต์");
            return 0;
        }
        let picked = {
            let Ok(mut c) = crate::cmd("fzf")
                .args(["--multi", "--delimiter=\t", "--with-nth=3", "--reverse", "--no-info"])
                .arg("--header=📁 เลือกโฟลเดอร์ที่จะย้ายเข้าวอลต์ (เข้ารหัส)\nTab=ติ๊ก/เอาออก  Ctrl-A=เลือกทั้งหมด  Ctrl-D=ไม่เลือกเลย  Enter=ตกลง  Esc=ยกเลิก\n   ขนาด     ไฟล์      แชท   โฟลเดอร์")
                .args(["--bind", "ctrl-a:select-all,ctrl-d:deselect-all", "--prompt=ค้นหา> "])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
            else {
                println!("ยกเลิก — ไม่ได้แตะอะไร");
                return 1;
            };
            if let Some(mut i) = c.stdin.take() {
                let _ = i.write_all(rows.as_bytes());
            }
            String::from_utf8_lossy(&c.wait_with_output().map(|o| o.stdout).unwrap_or_default()).into_owned()
        };
        let mut list_: Vec<String> = vec![];
        let mut tot: u64 = 0;
        for l in picked.lines() {
            let mut it = l.split('\t');
            let d = it.next().unwrap_or("");
            let kb: u64 = it.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            if !d.is_empty() {
                list_.push(d.to_string());
                tot += kb;
            }
        }
        if list_.is_empty() {
            println!("ยกเลิก — ไม่ได้แตะอะไร");
            return 1;
        }
        let vfree = df_k(&ctx.vault_mp());
        println!();
        println!("จะย้าย {} โฟลเดอร์เข้าวอลต์ (เข้ารหัส):", list_.len());
        for d in &list_ {
            println!("  • {}", t(ctx, d));
        }
        println!("  รวม {} MB · วอลต์ว่าง {} MB", tot / 1024, vfree / 1024);
        if tot + 524288 > vfree {
            println!("⛔ ที่ว่างในวอลต์ไม่พอ (ต้องเหลือเผื่อ 512 MB) — ไม่ได้แตะอะไร");
            println!("   เลือกน้อยลง หรือขยายวอลต์: ล็อกก่อนแล้ว hdiutil resize -size <ขนาดใหม่> \"{}\"", p2s(&crate::vault::mac::img(ctx)));
            return 1;
        }
        println!("  • ที่เดิมกลายเป็นลิงก์ชี้เข้าวอลต์ — path เดิมใช้ได้เหมือนเดิม · ตอนล็อกเปิดไม่ได้และถูกซ่อน");
        println!("  • ของเดิมเก็บสำรองไว้ที่ ~/.ccrm-plain-backup (ไม่เข้ารหัส) จนกว่าจะสั่ง ccrm lock-cleanup");
        println!("  • ย้ายคืนได้ทีละโฟลเดอร์: เปิด ccrm เลือกแชทแล้วกด Ctrl-E");
        println!("  • ปิดโปรแกรมที่เปิดโฟลเดอร์พวกนี้อยู่ก่อน (VS Code, Finder, AI) ไม่งั้นอันนั้นจะถูกข้าม");
        lp_flush();
        tty("ย้ายเลยไหม? พิมพ์ y แล้วกด Enter (กด Enter เฉยๆ = ยกเลิก): ");
        if !yes(&tty_line()) {
            println!("ยกเลิก — ไม่ได้แตะอะไร");
            return 1;
        }
        let (mut ok_n, mut fail) = (0, vec![]);
        for (i, d) in list_.iter().enumerate() {
            println!();
            println!("[{}/{}] {}", i + 1, list_.len(), t(ctx, d));
            lp_flush();
            // ย้ายตัวแม่ไปแล้ว ตัวลูกจะอยู่ในวอลต์ไปด้วย
            let st = state(ctx, d);
            if st != "ok" {
                println!("  ย้ายไปพร้อมโฟลเดอร์แม่แล้ว / ไม่ต้องย้าย ({})", st);
                ok_n += 1;
                continue;
            }
            if project_in(ctx, d, "go") {
                ok_n += 1;
            } else {
                fail.push(d.clone());
            }
        }
        println!();
        if fail.is_empty() {
            println!("✓ เสร็จครบ {} โฟลเดอร์", ok_n);
            0
        } else {
            println!("⚠ สำเร็จ {} จาก {} — ไม่สำเร็จ (ของเดิมไม่ถูกแตะ ดูเหตุผลข้างบน):", ok_n, list_.len());
            for d in &fail {
                println!("  • {}", t(ctx, d));
            }
            1
        }
    }

    // ---------------- ccrm lock-cleanup ----------------
    fn du_line(p: &str) {
        println!("{}\t{}", du_h(p), p);
    }

    pub fn cleanup(ctx: &Ctx) -> i32 {
        let bk = ctx.home.join(".ccrm-plain-backup");
        if !bk.is_dir() {
            println!("ไม่มีข้อมูลสำรองค้าง");
            return 0;
        }
        if !ctx.vault_mounted() {
            println!("ปลดล็อกวอลต์ก่อน (ให้แน่ใจว่ารหัสใช้ได้) แล้วค่อยลบ");
            return 1;
        }
        // ชื่อสำรองขึ้นต้นด้วยจุด (.gemini.xxx) — โชว์ก่อน แล้วค่อยชื่อปกติ
        let mut names: Vec<String> = fs::read_dir(&bk).map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        names.sort();
        let bks = p2s(&bk);
        for n in names.iter().filter(|n| n.starts_with('.') && !n.starts_with("..") && n.len() > 1) {
            du_line(&format!("{}/{}", bks, n));
        }
        for n in names.iter().filter(|n| !n.starts_with('.') && n.as_str() != "ext-backups.txt") {
            du_line(&format!("{}/{}", bks, n));
        }
        let (mut ext, mut miss) = (vec![], vec![]);
        let eb = bk.join("ext-backups.txt");
        if eb.is_file() {
            for p in list::read_lines(&eb) {
                if !p.contains(".ccrm-plain-") {
                    continue;
                }
                if fs::symlink_metadata(&p).is_ok() && Path::new(&p).exists() {
                    ext.push(p);
                } else {
                    miss.push(p);
                }
            }
            for p in &ext {
                du_line(p);
            }
        }
        print!("ลบสำเนาเดิมที่ไม่เข้ารหัสทั้งหมดนี้? (ข้อมูลในวอลต์ยังอยู่ครบ) พิมพ์ y แล้วกด Enter (กด Enter เฉยๆ = ยกเลิก): ");
        if !yes(&tty_line()) {
            println!("ยกเลิก");
            return 1;
        }
        for p in &ext {
            rm_rf(p);
        }
        if !miss.is_empty() {
            // ดิสก์ภายนอกไม่ได้เสียบ — เก็บรายการไว้ ลบครั้งหน้า
            for n in &names {
                if n != "ext-backups.txt" {
                    rm_rf(&format!("{}/{}", bks, n));
                }
            }
            let _ = fs::write(&eb, miss.iter().map(|m| format!("{}\n", m)).collect::<String>());
            println!("ลบแล้ว ยกเว้นสำเนาบนดิสก์ที่ไม่ได้เสียบอยู่ (เสียบแล้วสั่ง ccrm lock-cleanup อีกรอบ):");
            for m in &miss {
                println!("  {}", m);
            }
            return 0;
        }
        rm_rf(&bks);
        if !bk.exists() {
            println!("ลบแล้ว");
            0
        } else {
            1
        }
    }
}

// =====================================================================
#[cfg(windows)]
pub(crate) mod win {
    use super::{item_of, pick_numbers, ts};
    use crate::ctx::{p2s, starts_with_ci, Ctx};
    use crate::list::{self, fmt_size};
    use crate::vault::win::{is_junction, link_target, read_host, read_lines, yes};
    use std::fs;
    use std::io::{BufRead, Write};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    const MARKERS: [&str; 21] = [
        ".git", "package.json", "composer.json", "pyproject.toml", "requirements.txt", "setup.py", "go.mod", "Cargo.toml", "pom.xml", "build.gradle", "Gemfile",
        "pubspec.yaml", "deno.json", "Makefile", "CMakeLists.txt", "CLAUDE.md", "AGENTS.md", ".claude", "next.config.js", "vite.config.ts", "tsconfig.json",
    ];
    const VAULT_LINKS: [&str; 4] = [".claude", ".codex", ".kimi-code", ".gemini"];
    const EXT_LIST: &str = "ext-links.txt";

    /// สี ($cB $cD …) — conhost ที่เปิด VT ไม่ได้ = ไม่มีสี (ไม่งั้นขึ้น ←[36m ดิบ)
    struct Col {
        b: &'static str,
        d: &'static str,
        r: &'static str,
        g: &'static str,
        y: &'static str,
        c: &'static str,
        z: &'static str,
        tl: &'static str,
        bl: &'static str,
    }

    fn col(ctx: &Ctx) -> Col {
        let vt = crate::win::vt_on();
        let e = |s: &'static str| if vt { s } else { "" };
        // ╭╰ ไม่มีในฟอนต์ conhost บางตัว — ใช้ ┌└ แทนเมื่อไม่ใช่ Windows Terminal
        let (tl, bl) = if ctx.ic.emoji { ("╭", "╰") } else { ("┌", "└") };
        Col { b: e("\x1b[1m"), d: e("\x1b[2m"), r: e("\x1b[31m"), g: e("\x1b[32m"), y: e("\x1b[33m"), c: e("\x1b[36m"), z: e("\x1b[0m"), tl, bl }
    }

    fn w(s: &str) {
        let mut o = std::io::stdout().lock();
        let _ = o.write_all(s.as_bytes());
        let _ = o.flush();
    }

    // ---------------- popup บนจอแยก ----------------
    fn ui_w() -> i64 {
        crate::win::width().min(100) - 4
    }

    fn clear() {
        let _ = Command::new("cmd").args(["/c", "cls"]).status();
    }

    /// อีโมจิ (🔒📁⛔⚠) ใน popup ใต้ fzf ทำให้ ConPTY ค้างกลางทาง — แปลงเป็นข้อความก่อนพิมพ์ (Format-UiText)
    fn fmt(t: &str) -> String {
        let mut t = t.to_string();
        if !crate::win::vt_on() {
            let re = regex::Regex::new("\x1b\\[[0-9;?]*[A-Za-z]").unwrap();
            t = re.replace_all(&t, "").into_owned();
        }
        t.replace("🔒📁", "[ล็อก+โฟลเดอร์]").replace('🔒', "[ล็อก]").replace(['📁', '📂'], "").replace('⛔', "×").replace('⚠', "!")
    }

    fn ui_open(ctx: &Ctx, title: &str) {
        let k = col(ctx);
        let wd = ui_w();
        if crate::win::vt_on() {
            w("\x1b[?1049h\x1b[2J\x1b[H");
        } else {
            clear();
        }
        w("\n\n");
        w(&format!("  {}{}─ {}{}{}{} {}{}\n", k.c, k.tl, k.b, fmt(title), k.z, k.c, "─".repeat((wd - 24).max(4) as usize), k.z));
        w(&format!("  {}│{}\n", k.c, k.z));
    }

    fn say(ctx: &Ctx, t: &str) {
        let k = col(ctx);
        w(&format!("  {}│{}  {}{}\n", k.c, k.z, fmt(t), k.z));
    }

    fn read_line() -> String {
        let mut s = String::new();
        let _ = std::io::stdin().lock().read_line(&mut s);
        s.trim_end_matches(['\n', '\r']).to_string()
    }

    fn close_ui(ctx: &Ctx) {
        let k = col(ctx);
        let wd = ui_w();
        w(&format!("  {}│{}\n", k.c, k.z));
        w(&format!("  {}{}{}{}\n", k.c, k.bl, "─".repeat((wd - 2).max(4) as usize), k.z));
        w("\n");
        w(&format!("  {}กด Enter เพื่อกลับไปที่รายการ{} ", k.d, k.z));
        let _ = read_line();
        if crate::win::vt_on() {
            w("\x1b[?1049l");
        } else {
            clear();
        }
        crate::win::restore_mode();
    }

    fn ask_line(ctx: &Ctx, q: &str) -> String {
        let k = col(ctx);
        w(&format!("  {}│{}\n", k.c, k.z));
        w(&format!("  {}│{}  {}{}{}", k.c, k.z, k.y, q, k.z));
        read_line()
    }

    fn ask_yes(ctx: &Ctx, q: &str) -> bool {
        yes(&ask_line(ctx, q))
    }

    // ---------------- เครื่องมือ ----------------
    fn plain_backup(ctx: &Ctx) -> PathBuf {
        ctx.home.join(".ccrm-plain-backup")
    }

    fn proj_list_file(ctx: &Ctx) -> PathBuf {
        ctx.home.join(".claude").join(".ccrm").join("projects.tsv")
    }

    fn show(ctx: &Ctx, p: &str) -> String {
        ctx.show_p(p)
    }

    /// Get-TreeSig: จำนวนไฟล์ + ไบต์รวม (ไม่เดินเข้า junction — ตรงกับ robocopy /XJ)
    pub(crate) fn tree_sig(p: &Path) -> (u64, u64) {
        fn walk(p: &Path, n: &mut u64, s: &mut u64) {
            let Ok(rd) = fs::read_dir(p) else { return };
            for e in rd.flatten() {
                let Ok(m) = fs::symlink_metadata(e.path()) else { continue };
                if m.file_type().is_symlink() {
                    continue;
                }
                if m.is_dir() {
                    walk(&e.path(), n, s);
                } else {
                    *n += 1;
                    *s += m.len();
                }
            }
        }
        let (mut n, mut s) = (0, 0);
        walk(p, &mut n, &mut s);
        (n, s)
    }

    /// (New-Object System.IO.DriveInfo $vl).AvailableFreeSpace
    pub(crate) fn free_bytes(root: &str) -> u64 {
        let w: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
        let mut avail = 0u64;
        unsafe {
            windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(w.as_ptr(), &mut avail, std::ptr::null_mut(), std::ptr::null_mut());
        }
        avail
    }

    /// Remove-Item -Recurse -Force — ไฟล์ read-only (เช่น .git/objects) ต้องปลด attribute ก่อนถึงจะลบได้
    pub(crate) fn rm_rf(p: &Path) {
        if fs::remove_dir_all(p).is_ok() || fs::symlink_metadata(p).is_err() {
            return;
        }
        fn unro(p: &Path) {
            let Ok(m) = fs::symlink_metadata(p) else { return };
            if m.file_type().is_symlink() {
                return;
            }
            if m.permissions().readonly() {
                let mut pm = m.permissions();
                #[allow(clippy::permissions_set_readonly_false)]
                pm.set_readonly(false);
                let _ = fs::set_permissions(p, pm);
            }
            if m.is_dir() {
                if let Ok(rd) = fs::read_dir(p) {
                    for e in rd.flatten() {
                        unro(&e.path());
                    }
                }
            }
        }
        unro(p);
        let _ = fs::remove_dir_all(p);
    }

    /// New-Item -ItemType Junction
    pub(crate) fn mk_junction(p: &Path, target: &str) -> bool {
        let ok = Command::new("cmd").arg("/c").arg("mklink").arg("/J").arg(p).arg(target).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false);
        ok && is_junction(p)
    }

    /// robocopy ด้วย flag เดิม — คืน exit code (≥8 = ล้ม)
    fn robocopy(src: &Path, dst: &str) -> i32 {
        Command::new("robocopy")
            .arg(src)
            .arg(dst)
            .args(["/E", "/COPY:DAT", "/XJ", "/R:1", "/W:1", "/NFL", "/NDL", "/NJH", "/NJS", "/NP"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .ok()
            .and_then(|s| s.code())
            .unwrap_or(16)
    }

    fn append_crlf(p: &Path, line: &str) {
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(p) {
            let _ = f.write_all(format!("{}\r\n", line).as_bytes());
        }
    }

    /// Get-Item ... .FullName — path เต็ม (ไม่ตามลิงก์)
    fn full(p: &str) -> String {
        std::path::absolute(p).map(|x| p2s(&x)).unwrap_or_else(|_| p.to_string())
    }

    fn trim_bs(s: &str) -> String {
        s.trim_end_matches('\\').to_string()
    }

    fn like_prefix(s: &str, pre: &str) -> bool {
        starts_with_ci(s, pre)
    }

    // ---------------- สถานะ ----------------
    /// โฟลเดอร์ใหญ่/ของระบบ — ห้ามย้ายทั้งก้อน
    fn denied(ctx: &Ctx, p: &str) -> bool {
        let p = trim_bs(p);
        let drive = regex::Regex::new(r"^[A-Za-z]:$").unwrap();
        let share = regex::Regex::new(r"^\\\\[^\\]+\\[^\\]+$").unwrap();
        if drive.is_match(&p) || share.is_match(&p) {
            return true;
        }
        let h = trim_bs(&ctx.home_s());
        let env = |k: &str| std::env::var(k).ok().filter(|s| !s.is_empty());
        let parent = Path::new(&h).parent().map(p2s).unwrap_or_default();
        let mut exact: Vec<String> = vec![parent, h.clone()];
        for k in ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramData", "OneDrive", "PUBLIC"] {
            if let Some(v) = env(k) {
                exact.push(v);
            }
        }
        for d in ["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos", "OneDrive", "Favorites", "Links", "Saved Games", "Contacts", "Searches", "3D Objects", "AppData"] {
            exact.push(format!("{}\\{}", h, d));
        }
        for d in &exact {
            if d.is_empty() {
                continue;
            }
            if p.eq_ignore_ascii_case(&trim_bs(d)) || p.to_lowercase() == trim_bs(d).to_lowercase() {
                return true;
            }
        }
        let mut under: Vec<String> = vec![format!("{}\\AppData", h)];
        for k in ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramData"] {
            if let Some(v) = env(k) {
                under.push(v);
            }
        }
        for d in under {
            if like_prefix(&p, &(trim_bs(&d) + "\\")) {
                return true;
            }
        }
        // โฟลเดอร์ซ่อนใน home (.ssh .config ...)
        if like_prefix(&p, &format!("{}\\.", h)) {
            return true;
        }
        // ครอบของสำคัญไว้ข้างใน (home, ที่เก็บวอลต์)
        let vd = p2s(&ctx.lad.join("ccrm"));
        for d in [h.clone(), vd] {
            if like_prefix(&(trim_bs(&d) + "\\"), &(p.clone() + "\\")) {
                return true;
            }
        }
        false
    }

    /// มีโปรแกรมเปิดไฟล์/cwd อยู่ข้างใน = Windows ไม่ยอมให้เปลี่ยนชื่อโฟลเดอร์ — ลองเปลี่ยนแล้วเปลี่ยนกลับ
    fn busy(ctx: &Ctx, p: &str) -> bool {
        let pp = Path::new(p);
        let leaf = pp.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let tmp = pp.with_file_name(format!("{}.ccrm-busy-check", leaf));
        if fs::rename(pp, &tmp).is_err() {
            return true;
        }
        if fs::rename(&tmp, pp).is_err() {
            let _ = ctx;
            println!("  ! เปลี่ยนชื่อกลับไม่ได้: {}.ccrm-busy-check", leaf);
            return true;
        }
        false
    }

    /// out=ย้ายคืนได้ in=อยู่ในวอลต์แล้ว deny gone ok
    fn state(ctx: &Ctx, d: &str, vl: char) -> &'static str {
        if fs::symlink_metadata(d).is_err() {
            return "gone";
        }
        if is_junction(Path::new(d)) {
            let t = link_target(Path::new(d));
            if like_prefix(&t, &format!("{}:\\projects-code\\", vl)) {
                return "out";
            }
            if like_prefix(&t, &format!("{}:\\", vl)) {
                return "in";
            }
        }
        if like_prefix(d, &format!("{}:\\", vl)) {
            return "in";
        }
        let dd = trim_bs(d) + "\\";
        for k in VAULT_LINKS {
            if like_prefix(&dd, &format!("{}\\", p2s(&ctx.home.join(k)))) {
                return "in";
            }
        }
        for ln in read_lines(Path::new(&format!("{}:\\{}", vl, EXT_LIST))) {
            let a: Vec<&str> = ln.split('|').collect();
            if a.len() == 2 && like_prefix(&dd, &(trim_bs(a[0]) + "\\")) {
                return "in";
            }
        }
        if denied(ctx, &full(d)) {
            return "deny";
        }
        "ok"
    }

    fn remove_records(ctx: &Ctx, p: &str, vl: char) {
        for f in [PathBuf::from(format!("{}:\\{}", vl, EXT_LIST)), proj_list_file(ctx)] {
            if !f.exists() {
                continue;
            }
            let keep: Vec<String> = read_lines(&f).into_iter().filter(|l| !(like_prefix(l, &format!("{}|", p)) || like_prefix(l, &format!("{}\t", p)))).collect();
            let s: String = keep.iter().map(|l| format!("{}\r\n", l)).collect();
            let _ = fs::write(&f, s);
        }
    }

    // ---------------- เข้า ----------------
    fn project_in(ctx: &Ctx, cw: &str, vl: char, mode: &str) -> bool {
        let k = col(ctx);
        if fs::symlink_metadata(cw).is_err() {
            say(ctx, &format!("ไม่พบโฟลเดอร์ {}", show(ctx, cw)));
            return false;
        }
        if is_junction(Path::new(cw)) {
            say(ctx, &format!("{} เป็นลิงก์ไปที่อื่น — ย้ายโฟลเดอร์ปลายทางเองแทน", show(ctx, cw)));
            return false;
        }
        let p = trim_bs(&full(cw));
        let found = MARKERS.iter().find(|m| Path::new(&p).join(m).exists());
        if mode.is_empty() {
            say(ctx, "กำลังตรวจขนาด ...");
        }
        let sig = tree_sig(Path::new(&p));
        let (n, bytes) = sig;
        let free = free_bytes(&format!("{}:\\", vl));
        if bytes + 512 * 1024 * 1024 > free {
            say(ctx, &format!("{}× ที่ว่างในวอลต์ไม่พอ: ต้องใช้ {}B แต่ว่าง {}B (ต้องเหลือเผื่อ 512 MB)", k.r, fmt_size(bytes), fmt_size(free)));
            return false;
        }
        if busy(ctx, &p) {
            say(ctx, &format!("{}× มีโปรแกรมเปิดไฟล์/อยู่ในโฟลเดอร์นี้ — ปิด VS Code / terminal ที่ cd อยู่ข้างใน แล้วลองใหม่", k.r));
            return false;
        }
        let name = Path::new(&p).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut rel = format!("projects-code\\{}", name);
        let mut m = 2;
        while Path::new(&format!("{}:\\{}", vl, rel)).exists() {
            rel = format!("projects-code\\{}-{}", name, m);
            m += 1;
        }
        let dst = format!("{}:\\{}", vl, rel);
        let stamp = ts();
        if mode == "check" {
            say(ctx, &format!(" • {}  →  {}   {}({}B, {} ไฟล์){}", show(ctx, &p), dst, k.d, fmt_size(bytes), n, k.z));
            if found.is_none() {
                say(ctx, &format!("   {}! ไม่เจอไฟล์ที่บอกว่าเป็นโปรเจกต์ (.git, package.json ฯลฯ){}", k.y, k.z));
            }
            if bytes > 5 * 1024 * 1024 * 1024 {
                say(ctx, &format!("   {}! ใหญ่เกิน 5 GB — ใช้เวลาคัดลอกนาน{}", k.y, k.z));
            }
            return true;
        }
        if mode != "go" {
            say(ctx, &format!("{}ย้ายโฟลเดอร์โปรเจกต์เข้าวอลต์ (เข้ารหัส){}", k.b, k.z));
            say(ctx, "");
            say(ctx, &format!("  จาก:  {}   ({}B, {} ไฟล์)", show(ctx, &p), fmt_size(bytes), n));
            say(ctx, &format!("  ไป:   {}   (ในวอลต์)", dst));
            if found.is_none() {
                say(ctx, &format!("  {}! ไม่เจอไฟล์ที่บอกว่าเป็นโปรเจกต์ (.git, package.json ฯลฯ) — แน่ใจนะว่าเป็นโฟลเดอร์โปรเจกต์{}", k.y, k.z));
            }
            if bytes > 5 * 1024 * 1024 * 1024 {
                say(ctx, &format!("  {}! ใหญ่เกิน 5 GB — ใช้เวลาคัดลอกนาน{}", k.y, k.z));
            }
            say(ctx, "  ผลลัพธ์:");
            say(ctx, &format!("   • ที่เดิม ({}) กลายเป็น junction ชี้เข้าวอลต์ — path เดิมใช้ได้เหมือนเดิม (VS Code, terminal, resume แชท)", show(ctx, &p)));
            say(ctx, "   • ตอนล็อก เปิดโฟลเดอร์นี้ไม่ได้ (Explorer / VS Code / AI ทุกตัว)");
            say(ctx, "   • แถวแชทที่ใช้โฟลเดอร์นี้จะขึ้น 🔒📁");
            say(ctx, "   • ของเดิมเก็บสำรองไว้ใน ~\\.ccrm-plain-backup (ไม่เข้ารหัส) จนกว่าจะสั่ง ccrm lock-cleanup");
            say(ctx, "   • ลืมรหัส + lock-reset = โค้ดชุดนี้เปิดไม่ได้ด้วย (ถ้ายังไม่ cleanup ยังกู้จากสำรองได้)");
            say(ctx, "  ย้ายคืนได้: กด Ctrl-E ที่แถวนี้อีกครั้ง แล้วเลือกโฟลเดอร์ที่ขึ้นว่า \"ย้ายคืนได้\"");
            if !ask_yes(ctx, "ย้ายเลยไหม? พิมพ์ y แล้วกด Enter (กด Enter เฉยๆ = ยกเลิก): ") {
                say(ctx, "ยกเลิก — ไม่ได้แตะอะไร");
                return false;
            }
            if found.is_none() && !ask_yes(ctx, "ยืนยันอีกครั้ง (ไม่เจอไฟล์โปรเจกต์) พิมพ์ y: ") {
                say(ctx, "ยกเลิก — ไม่ได้แตะอะไร");
                return false;
            }
        }
        say(ctx, &format!("กำลังคัดลอก … ({}B — โฟลเดอร์ใหญ่อาจใช้หลายนาที อย่าปิดหน้าต่าง)", fmt_size(bytes)));
        if robocopy(Path::new(&p), &dst) >= 8 {
            rm_rf(Path::new(&dst));
            say(ctx, &format!("{}✗ คัดลอกไม่สำเร็จ — ของเดิมไม่ถูกแตะ", k.r));
            return false;
        }
        if tree_sig(Path::new(&dst)) != sig {
            rm_rf(Path::new(&dst));
            say(ctx, &format!("{}✗ คัดลอกไม่ครบ — ของเดิมไม่ถูกแตะ", k.r));
            return false;
        }
        // ของเดิม: ไดรฟ์เดียวกับ home = ย้ายเข้า ~\.ccrm-plain-backup (เร็ว) · คนละไดรฟ์ = เปลี่ยนชื่อไว้ข้างๆ
        let pb = plain_backup(ctx);
        let _ = fs::create_dir_all(&pb);
        let pbs = p2s(&pb);
        let same_drive = p.len() >= 2 && pbs.len() >= 2 && p[..2].eq_ignore_ascii_case(&pbs[..2]);
        let (bk, ext_bk) = if same_drive { (pb.join(format!("project-{}.{}", name, stamp)), false) } else { (PathBuf::from(format!("{}.ccrm-plain-{}", p, stamp)), true) };
        if fs::rename(&p, &bk).is_err() {
            rm_rf(Path::new(&dst));
            say(ctx, &format!("{}✗ ย้ายของเดิมไปสำรองไม่ได้ — ของเดิมไม่ถูกแตะ", k.r));
            return false;
        }
        if !mk_junction(Path::new(&p), &dst) {
            let _ = fs::rename(&bk, &p);
            rm_rf(Path::new(&dst));
            say(ctx, &format!("{}✗ สร้าง junction ไม่ได้ — คืนของเดิมแล้ว", k.r));
            return false;
        }
        if ext_bk {
            append_crlf(&pb.join("ext-backups.txt"), &p2s(&bk));
        }
        remove_records(ctx, &p, vl);
        append_crlf(Path::new(&format!("{}:\\{}", vl, EXT_LIST)), &format!("{}|{}", p, rel));
        let pl = proj_list_file(ctx);
        if let Some(d) = pl.parent() {
            let _ = fs::create_dir_all(d);
        }
        append_crlf(&pl, &format!("{}\t{}", p, rel));
        say(ctx, &format!("{}✓ ย้ายแล้ว — {} → {} ({} ไฟล์)", k.g, show(ctx, &p), dst, n));
        true
    }

    // ---------------- ออก ----------------
    fn out_impl(ctx: &Ctx, p: &str, vl: char) -> bool {
        let k = col(ctx);
        if fs::symlink_metadata(p).is_err() || !is_junction(Path::new(p)) {
            say(ctx, &format!("{} ไม่ได้เป็น junction เข้าวอลต์ — ไม่มีอะไรต้องย้ายคืน", show(ctx, p)));
            return false;
        }
        let p = trim_bs(&full(p));
        let dst = link_target(Path::new(&p));
        if !like_prefix(&dst, &format!("{}:\\projects-code\\", vl)) || !Path::new(&dst).exists() {
            say(ctx, &format!("{} ไม่ได้ชี้เข้า {}:\\projects-code — ไม่แตะ", show(ctx, &p), vl));
            return false;
        }
        if busy(ctx, &dst) {
            say(ctx, &format!("{}× มีโปรแกรมเปิดไฟล์/อยู่ในโฟลเดอร์นี้ — ปิด VS Code / terminal ที่ cd อยู่ข้างใน แล้วลองใหม่", k.r));
            return false;
        }
        let sig = tree_sig(Path::new(&dst));
        let n = sig.0;
        say(ctx, &format!("{}ย้ายโฟลเดอร์โปรเจกต์ออกจากวอลต์ (กลับไปไม่เข้ารหัส){}", k.b, k.z));
        say(ctx, "");
        say(ctx, &format!("  จาก:  {}   ({}B, {} ไฟล์ ในวอลต์)", dst, fmt_size(sig.1), n));
        say(ctx, &format!("  ไป:   {}   (โฟลเดอร์จริงที่เดิม)", show(ctx, &p)));
        say(ctx, "  ผลลัพธ์:");
        say(ctx, "   • ไฟล์กลับไปอยู่ที่เดิมแบบไม่เข้ารหัส เปิดได้แม้ตอนล็อก");
        say(ctx, "   • สำเนาในวอลต์ถูกลบหลังคัดลอกครบ");
        say(ctx, "   • แถวแชทจะเหลือแค่ 🔒 (ไม่มี 📁)");
        say(ctx, "  ย้ายเข้าใหม่ได้: กด Ctrl-E อีกครั้ง");
        if !ask_yes(ctx, "ย้ายคืนเลยไหม? พิมพ์ y แล้วกด Enter (กด Enter เฉยๆ = ยกเลิก): ") {
            say(ctx, "ยกเลิก — ไม่ได้แตะอะไร");
            return false;
        }
        // junction: remove_dir ลบแค่ตัวลิงก์
        let _ = fs::remove_dir(&p);
        say(ctx, "คัดลอก ...");
        if robocopy(Path::new(&dst), &p) >= 8 || tree_sig(Path::new(&p)) != sig {
            rm_rf(Path::new(&p));
            mk_junction(Path::new(&p), &dst);
            say(ctx, &format!("{}✗ คัดลอกกลับไม่ครบ — คืนเป็น junction เหมือนเดิม ข้อมูลในวอลต์ไม่ถูกแตะ", k.r));
            return false;
        }
        rm_rf(Path::new(&dst));
        remove_records(ctx, &p, vl);
        say(ctx, &format!("{}✓ ย้ายคืนแล้ว — {} ({} ไฟล์)", k.g, show(ctx, &p), n));
        true
    }

    // ---------------- Ctrl-E ----------------
    fn batch(ctx: &Ctx, nums: &[usize], sel: &[String], states: &[&str], vl: char) {
        let k = col(ctx);
        say(ctx, "");
        say(ctx, &format!("{}ย้ายโฟลเดอร์โปรเจกต์เข้าวอลต์ (เข้ารหัส) — หลายโฟลเดอร์{}", k.b, k.z));
        say(ctx, "");
        let mut go = vec![];
        for &i in nums {
            let d = &sel[i];
            match states[i] {
                "ok" => {
                    if project_in(ctx, d, vl, "check") {
                        go.push(i);
                    }
                }
                "out" => say(ctx, &format!(" • {}{} — ย้ายเข้าแล้ว ข้าม (ย้ายคืนให้เลือกทีละอัน){}", k.d, show(ctx, d), k.z)),
                "in" => say(ctx, &format!(" • {}{} — อยู่ในวอลต์อยู่แล้ว ข้าม{}", k.d, show(ctx, d), k.z)),
                "deny" => say(ctx, &format!(" • {}{} — × โฟลเดอร์ใหญ่/ระบบ ข้าม{}", k.r, show(ctx, d), k.z)),
                _ => say(ctx, &format!(" • {}{} — ไม่มีแล้ว ข้าม{}", k.d, show(ctx, d), k.z)),
            }
        }
        if go.is_empty() {
            say(ctx, "");
            say(ctx, "ไม่มีโฟลเดอร์ที่ย้ายได้ — ไม่ได้แตะอะไร");
            return;
        }
        say(ctx, "");
        say(ctx, "  ผลลัพธ์ (ทุกโฟลเดอร์ข้างบน):");
        say(ctx, "   • ที่เดิมกลายเป็น junction ชี้เข้าวอลต์ — path เดิมใช้ได้เหมือนเดิม (VS Code, terminal, resume แชท)");
        say(ctx, "   • ตอนล็อก เปิดโฟลเดอร์พวกนี้ไม่ได้ (Explorer / VS Code / AI ทุกตัว)");
        say(ctx, "   • ของเดิมเก็บสำรองไว้ใน ~\\.ccrm-plain-backup (ไม่เข้ารหัส) จนกว่าจะสั่ง ccrm lock-cleanup");
        say(ctx, "   • ลืมรหัส + lock-reset = โค้ดพวกนี้เปิดไม่ได้ด้วย (ถ้ายังไม่ cleanup ยังกู้จากสำรองได้)");
        say(ctx, "  ย้ายคืนได้ทีละโฟลเดอร์: กด Ctrl-E แล้วเลือกโฟลเดอร์ที่ขึ้นว่า \"ย้ายคืนได้\"");
        if !ask_yes(ctx, &format!("ย้ายทั้ง {} โฟลเดอร์เลยไหม? พิมพ์ y แล้วกด Enter (กด Enter เฉยๆ = ยกเลิก): ", go.len())) {
            say(ctx, "ยกเลิก — ไม่ได้แตะอะไร");
            return;
        }
        let mut done = 0;
        for &i in &go {
            let d = &sel[i];
            // ย้ายตัวแม่ไปแล้ว ตัวลูกจะกลายเป็นอยู่ในวอลต์ — เช็คสถานะใหม่ก่อนทุกอัน
            if state(ctx, d, vl) != "ok" {
                say(ctx, &format!(" • {}{} — ย้ายไปพร้อมโฟลเดอร์แม่แล้ว{}", k.d, show(ctx, d), k.z));
                done += 1;
                continue;
            }
            say(ctx, "");
            say(ctx, &format!("{}{}{}", k.b, show(ctx, d), k.z));
            if project_in(ctx, d, vl, "go") {
                done += 1;
            }
        }
        say(ctx, "");
        if done == go.len() {
            say(ctx, &format!("{}✓ เสร็จครบ {} โฟลเดอร์{}", k.g, done, k.z));
        } else {
            say(ctx, &format!("{}! สำเร็จ {} จาก {} โฟลเดอร์ (ดูข้อความข้างบน){}", k.y, done, go.len(), k.z));
        }
    }

    fn move_impl(ctx: &Ctx, target: &str, tag: &str) {
        let k = col(ctx);
        let it = item_of(target, tag);
        let vl = ctx.vault_letter();
        let Some(vl) = vl.filter(|_| ctx.vault_configured()) else {
            say(ctx, "ต้องตั้งค่าล็อกและปลดล็อกอยู่ก่อน (ccrm lock-setup / ccrm unlock)");
            return;
        };
        say(ctx, &format!("{}กำลังดูว่าแชทนี้ทำงานในโฟลเดอร์ไหนบ้าง ...{}", k.d, k.z));
        let list: Vec<(usize, String)> = list::cwds_of(ctx, &it).into_iter().take(6).collect();
        if list.is_empty() {
            home_flow(ctx, &it, vl);
            return;
        }
        say(ctx, "");
        say(ctx, &format!("{}โฟลเดอร์ที่แชทนี้ใช้ทำงาน{}", k.b, k.z));
        say(ctx, "");
        let mut sel = vec![String::new()];
        let mut states = vec![""];
        for (i, (c, d)) in list.iter().enumerate() {
            let st = state(ctx, d, vl);
            sel.push(d.clone());
            states.push(st);
            let txt = match st {
                "ok" => format!("{}ย้ายเข้าวอลต์ได้{}", k.g, k.z),
                "out" => format!("🔒 ย้ายเข้าวอลต์แล้ว {}(ย้ายคืนได้){}", k.g, k.z),
                "in" => "🔒 อยู่ในวอลต์อยู่แล้ว".to_string(),
                "deny" => format!("{}× โฟลเดอร์ใหญ่/ระบบ ห้ามย้าย{}", k.r, k.z),
                _ => format!("{}ไม่มีโฟลเดอร์นี้แล้ว{}", k.d, k.z),
            };
            say(ctx, &format!(" {}{}.{} {}", k.b, i + 1, k.z, show(ctx, d)));
            say(ctx, &format!("      {}ใช้ {} ครั้ง ·{} {}", k.d, c, k.z, txt));
        }
        let n = list.len();
        let ans = ask_line(ctx, "เลือกเลข เช่น 4 · 4,5 · 4-5 · a = ทุกอันที่ย้ายได้ (Enter เฉยๆ = ยกเลิก): ");
        // PowerShell -match ไม่สนตัวพิมพ์ · ตัดช่องว่างหัวท้ายก่อน
        let all = regex::Regex::new(r"^\s*(?i:a|all)\s*$|^\s*ทั้งหมด\s*$").unwrap();
        let nums = match pick_numbers(ans.trim(), n, &states, &all) {
            Ok(v) => v,
            Err(e) => {
                say(ctx, &e);
                return;
            }
        };
        if nums.len() > 1 {
            batch(ctx, &nums, &sel, &states, vl);
            return;
        }
        let i = nums[0];
        let d = &sel[i];
        say(ctx, "");
        match states[i] {
            "out" => {
                out_impl(ctx, d, vl);
            }
            "in" => say(ctx, &format!("🔒 {} อยู่ในวอลต์อยู่แล้ว (ไม่ได้ย้ายผ่าน Ctrl-E เลยไม่มี junction ให้ย้ายคืน)", show(ctx, d))),
            "deny" => say(ctx, &format!("{}× {} เป็นโฟลเดอร์ใหญ่/โฟลเดอร์ระบบ — ย้ายได้แค่โฟลเดอร์โปรเจกต์{}", k.r, show(ctx, d), k.z)),
            "gone" => say(ctx, &format!("ไม่พบโฟลเดอร์ {} แล้ว (ถูกลบหรือย้ายไป)", show(ctx, d))),
            _ => {
                project_in(ctx, d, vl, "");
            }
        }
    }

    // ---------------- แชทที่ทำงานแค่ใน ~ : ย้ายเฉพาะไฟล์ที่แชทสร้าง/แก้ ----------------
    /// มีโปรแกรมเปิดไฟล์อยู่ = เปิดแบบไม่แชร์ไม่ได้
    fn file_busy(p: &str) -> bool {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new().read(true).share_mode(0).open(p).is_err()
    }

    fn file_size(p: &str) -> u64 {
        fs::metadata(p).map(|m| m.len()).unwrap_or(0)
    }

    /// ไฟล์เดี่ยว → V:\home-files\<path เดิม> · คัดลอก → เทียบเนื้อไฟล์ → ของเดิมไปสำรอง → symlink ที่เดิม (ต้องมีสิทธิ์)
    /// สร้าง symlink ไม่ได้ (ไม่ใช่แอดมิน/ไม่เปิด Developer Mode) = ไม่ทิ้งลิงก์ บอกที่อยู่ใหม่แทน · คืน (สำเร็จ, มีลิงก์)
    fn file_in(ctx: &Ctx, p: &str, vl: char, stamp: &str) -> (bool, bool) {
        let k = col(ctx);
        if file_busy(p) {
            say(ctx, &format!("{}× {} — มีโปรแกรมเปิดไฟล์นี้อยู่ ปิดก่อนแล้วลองใหม่{}", k.r, show(ctx, p), k.z));
            return (false, false);
        }
        let root = PathBuf::from(format!("{}:\\", vl));
        let dst = crate::homefiles::file_dst(ctx, &root, p);
        let ds = p2s(&dst);
        if let Some(d) = dst.parent() {
            let _ = fs::create_dir_all(d);
        }
        if fs::copy(p, &dst).is_err() || !crate::homefiles::same_content(Path::new(p), &dst) {
            let _ = fs::remove_file(&dst);
            say(ctx, &format!("{}✗ {} — คัดลอกไม่ครบ ของเดิมไม่ถูกแตะ{}", k.r, show(ctx, p), k.z));
            return (false, false);
        }
        let bk = plain_backup(ctx).join(format!("home-files.{}", stamp)).join(crate::homefiles::rel_of(ctx, p));
        if let Some(d) = bk.parent() {
            let _ = fs::create_dir_all(d);
        }
        if fs::rename(p, &bk).is_err() {
            let _ = fs::remove_file(&dst);
            say(ctx, &format!("{}✗ {} — ย้ายของเดิมไปสำรองไม่ได้ ของเดิมไม่ถูกแตะ{}", k.r, show(ctx, p), k.z));
            return (false, false);
        }
        let linked = std::os::windows::fs::symlink_file(&dst, p).is_ok();
        let pl = proj_list_file(ctx);
        if let Some(d) = pl.parent() {
            let _ = fs::create_dir_all(d);
        }
        append_crlf(&pl.with_file_name("home-files.tsv"), &format!("{}\t{}", p, ds));
        if linked {
            say(ctx, &format!("{}✓ {} → {}{}", k.g, show(ctx, p), ds, k.z));
        } else {
            say(ctx, &format!("{}✓ {} ย้ายแล้ว — อยู่ที่ {} (ที่เดิมไม่มีลิงก์){}", k.g, show(ctx, p), ds, k.z));
        }
        (true, linked)
    }

    fn home_flow(ctx: &Ctx, it: &crate::list::Item, vl: char) {
        use crate::homefiles::{self, Kind};
        let k = col(ctx);
        say(ctx, "");
        say(ctx, &format!("📂 แชทนี้ทำงานแค่ใน ~ ({})", ctx.home_s()));
        say(ctx, &format!("{}~ ทั้งก้อนย้ายไม่ได้ — กำลังหาไฟล์ที่แชทนี้สร้าง/แก้ ...{}", k.d, k.z));
        let fd = homefiles::find(ctx, it);
        let mut items: Vec<homefiles::HItem> = vec![];
        let mut skip_in = fd.skip_in;
        for x in fd.items {
            if x.kind == Kind::Dir {
                match state(ctx, &x.path, vl) {
                    "ok" => items.push(x),
                    "in" | "out" => skip_in += x.files.len(),
                    "deny" => items.extend(x.files.iter().map(|f| homefiles::HItem { kind: Kind::File, path: f.clone(), files: vec![f.clone()] })),
                    _ => {}
                }
            } else {
                items.push(x);
            }
        }
        let mut skips = vec![];
        if fd.skip_cfg > 0 {
            skips.push(format!("{} ไฟล์ตั้งค่า/ซ่อน (~\\.xxx, AppData)", fd.skip_cfg));
        }
        if skip_in > 0 {
            skips.push(format!("{} อยู่ในวอลต์แล้ว", skip_in));
        }
        if fd.skip_out > 0 {
            skips.push(format!("{} อยู่นอก ~", fd.skip_out));
        }
        if fd.gone > 0 {
            skips.push(format!("{} ไม่มีแล้ว", fd.gone));
        }
        say(ctx, "");
        if items.is_empty() {
            say(ctx, "ไม่เจอไฟล์ที่แชทนี้สร้าง/แก้ไว้ใต้ ~ ที่ย้ายได้ — ไม่ได้แตะอะไร");
            if !skips.is_empty() {
                say(ctx, &format!("{}ข้าม: {}{}", k.d, skips.join(" · "), k.z));
            }
            say(ctx, &format!("   {}แชทใหม่: cd เข้าโฟลเดอร์โปรเจกต์ก่อน แล้วค่อยเริ่มแชท — ย้ายทั้งโฟลเดอร์ได้{}", k.d, k.z));
            return;
        }
        say(ctx, &format!("{}ไฟล์ที่แชทนี้สร้าง/แก้ไว้ใต้ ~{}", k.b, k.z));
        say(ctx, "");
        let mut tot: u64 = 0;
        for (i, x) in items.iter().enumerate() {
            if x.kind == Kind::Dir {
                let (_, b) = tree_sig(Path::new(&x.path));
                tot += b;
                say(ctx, &format!(" {}{}.{} 📁 {}   {}ทั้งโฟลเดอร์ · {}B · แชทแก้ {} ไฟล์{}", k.b, i + 1, k.z, show(ctx, &x.path), k.d, fmt_size(b).trim(), x.files.len(), k.z));
            } else {
                let b = file_size(&x.path);
                tot += b;
                say(ctx, &format!(" {}{}.{} 📄 {}   {}{}B{}", k.b, i + 1, k.z, show(ctx, &x.path), k.d, fmt_size(b).trim(), k.z));
            }
        }
        if !skips.is_empty() {
            say(ctx, &format!(" {}ข้าม: {}{}", k.d, skips.join(" · "), k.z));
        }
        say(ctx, "");
        say(ctx, "  ผลลัพธ์:");
        say(ctx, "   • 📁 ย้ายทั้งโฟลเดอร์ — ที่เดิมกลายเป็น junction ชี้เข้าวอลต์ path เดิมใช้ได้เหมือนเดิม");
        say(ctx, &format!("   • 📄 ย้ายไป {}:\\home-files\\… — ที่เดิมเป็นลิงก์ถ้าเครื่องยอม (แอดมิน/Developer Mode)", vl));
        say(ctx, "     ไม่งั้นที่เดิมจะไม่มีไฟล์ — เปิดแชทเดิมต่อ ต้องบอก AI ที่อยู่ใหม่เอง");
        say(ctx, "   • ตอนล็อก เปิดไฟล์พวกนี้ไม่ได้ (Explorer / VS Code / AI ทุกตัว)");
        say(ctx, "   • ของเดิมเก็บสำรองไว้ใน ~\\.ccrm-plain-backup (ไม่เข้ารหัส) จนกว่าจะสั่ง ccrm lock-cleanup");
        let ans = ask_line(ctx, "เลือก: Enter = ทั้งหมด · เลข เช่น 1,3 · 1-2 · n = ยกเลิก: ");
        let nums = match homefiles::pick_items(&ans, items.len()) {
            Ok(v) => v,
            Err(e) => {
                say(ctx, &e);
                return;
            }
        };
        let free = free_bytes(&format!("{}:\\", vl));
        if tot + 512 * 1024 * 1024 > free {
            say(ctx, &format!("{}× ที่ว่างในวอลต์ไม่พอ: ต้องใช้ {}B แต่ว่าง {}B (ต้องเหลือเผื่อ 512 MB){}", k.r, fmt_size(tot), fmt_size(free), k.z));
            return;
        }
        if !ask_yes(ctx, &format!("ย้าย {} รายการเข้าวอลต์เลยไหม? พิมพ์ y แล้วกด Enter (กด Enter เฉยๆ = ยกเลิก): ", nums.len())) {
            say(ctx, "ยกเลิก — ไม่ได้แตะอะไร");
            return;
        }
        let stamp = ts();
        let (mut done, mut nolink) = (0, 0);
        for &i in &nums {
            let x = &items[i - 1];
            say(ctx, "");
            let ok = if x.kind == Kind::Dir {
                say(ctx, &format!("{}{}{}", k.b, show(ctx, &x.path), k.z));
                state(ctx, &x.path, vl) == "ok" && project_in(ctx, &x.path, vl, "go")
            } else {
                let (ok, linked) = file_in(ctx, &x.path, vl, &stamp);
                if ok && !linked {
                    nolink += 1;
                }
                ok
            };
            if ok {
                done += 1;
            }
        }
        say(ctx, "");
        if done == nums.len() {
            say(ctx, &format!("{}✓ เสร็จครบ {} รายการ{}", k.g, done, k.z));
        } else {
            say(ctx, &format!("{}! สำเร็จ {} จาก {} รายการ (ดูข้อความข้างบน){}", k.y, done, nums.len(), k.z));
        }
        if nolink > 0 {
            say(ctx, &format!("{}! {} ไฟล์ไม่มีลิงก์ที่เดิม (เครื่องไม่ยอมให้สร้าง symlink) — เปิดจาก {}:\\home-files แทน{}", k.y, nolink, vl, k.z));
            say(ctx, &format!("   {}อยากให้มีลิงก์: เปิด Settings → System → For developers → Developer Mode{}", k.d, k.z));
        }
    }

    /// Ctrl-E (เรียกจาก fzf execute) — popup บนจอแยก แล้วกลับรายการ · สคริปต์เดิม exit 0 เสมอ
    pub fn project_move(ctx: &Ctx, target: &str, tag: &str) -> i32 {
        ui_open(ctx, "📁 Ctrl-E · ย้ายโปรเจกต์");
        move_impl(ctx, target, tag);
        close_ui(ctx);
        0
    }

    /// สคริปต์ Windows ไม่มีคำสั่ง project-out แยก (ย้ายคืนผ่าน Ctrl-E) — เพิ่มไว้ให้เหมือน mac
    pub fn project_out(ctx: &Ctx, p: &str) -> i32 {
        ui_open(ctx, "📂 ย้ายโปรเจกต์ออกจากวอลต์");
        let ok = match ctx.vault_letter() {
            Some(vl) => {
                let p = if let Some(r) = p.strip_prefix("~\\").or_else(|| p.strip_prefix("~/")) { p2s(&ctx.home.join(r)) } else { p.to_string() };
                out_impl(ctx, &p, vl)
            }
            None => {
                say(ctx, "ปลดล็อกวอลต์ก่อน");
                false
            }
        };
        close_ui(ctx);
        if ok {
            0
        } else {
            1
        }
    }

    // ---------------- ccrm lock-projects ----------------
    pub fn lock_projects(ctx: &Ctx, extra: &[String]) -> i32 {
        if std::env::var_os("CLAUDECODE").map(|v| !v.is_empty()).unwrap_or(false) {
            println!("รันจาก terminal ปกติ — ห้ามรันจากใน Claude Code");
            return 0;
        }
        if !ctx.vault_configured() {
            println!("ยังไม่ได้ตั้งค่าล็อก — พิมพ์ ccrm lock-setup ก่อน");
            return 0;
        }
        let Some(vl) = ctx.vault_letter() else {
            println!("วอลต์ล็อกอยู่ — สั่ง ccrm unlock ก่อน");
            return 0;
        };
        println!("กำลังหาโฟลเดอร์ที่แชททุกตัวใช้ทำงาน ...");
        // ลำดับเดียวกับ Get-ChildItem: ค่าย → path
        let mut items = list::collect(ctx);
        let grp = |t: list::Tag| match t {
            list::Tag::Claude => 0,
            list::Tag::Codex => 1,
            list::Tag::Kimi => 2,
            list::Tag::Gemini => 3,
        };
        items.sort_by_cached_key(|i| (grp(i.tag), p2s(&i.f).to_lowercase()));
        let mut cache = list::CwdCache::load(ctx.home.join(".claude").join(".ccrm").join("cwd4.tsv"));
        let mut order: Vec<String> = vec![];
        let mut count: std::collections::HashMap<String, (String, usize)> = std::collections::HashMap::new();
        for it in &items {
            let cw = cache.get(ctx, it);
            if cw.is_empty() || cw == "-" {
                continue;
            }
            let cw = trim_bs(&cw);
            let key = cw.to_lowercase();
            match count.get_mut(&key) {
                Some(e) => e.1 += 1,
                None => {
                    count.insert(key.clone(), (cw, 1));
                    order.push(key);
                }
            }
        }
        for a in extra.iter().filter(|s| !s.is_empty()) {
            let x = if let Some(r) = a.strip_prefix('~') { format!("{}{}", ctx.home_s(), r) } else { a.clone() };
            let fullp = std::path::absolute(&x).ok().map(|p| p2s(&p));
            let Some(fp) = fullp.filter(|p| Path::new(p).is_dir()) else {
                println!("  ! ไม่มีโฟลเดอร์ {} — ข้าม", a);
                continue;
            };
            let fp = trim_bs(&fp);
            let key = fp.to_lowercase();
            if !count.contains_key(&key) {
                count.insert(key.clone(), (fp, 0));
                order.push(key);
            }
        }
        println!("กำลังตรวจขนาดแต่ละโฟลเดอร์ ...");
        struct Cand {
            path: String,
            n: usize,
            files: u64,
            bytes: u64,
        }
        let mut cands: Vec<Cand> = vec![];
        for key in &order {
            let (p, n) = &count[key];
            if state(ctx, p, vl) != "ok" {
                continue;
            }
            let (files, bytes) = tree_sig(Path::new(p));
            cands.push(Cand { path: p.clone(), n: *n, files, bytes });
        }
        if cands.is_empty() {
            println!("ไม่มีโฟลเดอร์ที่ย้ายเข้าวอลต์ได้ (อยู่ในวอลต์แล้ว / เป็นโฟลเดอร์ระบบ / ไม่มีแล้ว)");
            println!("เพิ่มโฟลเดอร์เอง: ccrm lock-projects D:\\โปรเจกต์");
            return 0;
        }
        // คีย์ ASCII นำหน้า (fzf คืนภาษาไทยเพี้ยนบางเครื่อง) — ตัดสินจาก key เท่านั้น
        let rows: String = cands
            .iter()
            .enumerate()
            .map(|(i, c)| format!("k{:04}\t{:>8}  {:>7} ไฟล์  {:>3} แชท   {}\n", i, format!("{}B", fmt_size(c.bytes)), c.files, c.n, show(ctx, &c.path)))
            .collect();
        let hdr = "เลือกโฟลเดอร์ที่จะย้ายเข้าวอลต์ (เข้ารหัส)\nTab=ติ๊ก/เอาออก  Ctrl-A=เลือกทั้งหมด  Ctrl-D=ไม่เลือกเลย  Enter=ตกลง  Esc=ยกเลิก\n    ขนาด     ไฟล์      แชท   โฟลเดอร์";
        let out = match crate::cmd("fzf")
            .args(["--multi", "--delimiter", "\t", "--with-nth", "2", "--reverse", "--no-info", "--header", hdr, "--bind", "ctrl-a:select-all,ctrl-d:deselect-all", "--prompt", "ค้นหา> "])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
        {
            Ok(mut c) => {
                if let Some(mut i) = c.stdin.take() {
                    let _ = i.write_all(rows.as_bytes());
                }
                String::from_utf8_lossy(&c.wait_with_output().map(|o| o.stdout).unwrap_or_default()).into_owned()
            }
            Err(_) => String::new(),
        };
        crate::win::enable_vt();
        let re = regex::Regex::new(r"^k(\d{4})").unwrap();
        let list_: Vec<&Cand> = out.lines().filter_map(|l| re.captures(l.trim_start_matches('\u{feff}'))).filter_map(|c| c[1].parse::<usize>().ok()).filter_map(|i| cands.get(i)).collect();
        if list_.is_empty() {
            println!("ยกเลิก — ไม่ได้แตะอะไร");
            return 0;
        }
        let tot: u64 = list_.iter().map(|c| c.bytes).sum();
        let free = free_bytes(&format!("{}:\\", vl));
        println!();
        println!("จะย้าย {} โฟลเดอร์เข้าวอลต์ (เข้ารหัส):", list_.len());
        for c in &list_ {
            println!("  • {}  ({}B)", show(ctx, &c.path), fmt_size(c.bytes));
        }
        println!("  รวม {}B · วอลต์ว่าง {}B", fmt_size(tot), fmt_size(free));
        if tot + 512 * 1024 * 1024 > free {
            println!("× ที่ว่างในวอลต์ไม่พอ (ต้องเหลือเผื่อ 512 MB) — ไม่ได้แตะอะไร");
            println!("  เลือกน้อยลง หรือขยายวอลต์ด้วย VeraCrypt ก่อน");
            return 0;
        }
        println!("  • ที่เดิมกลายเป็น junction ชี้เข้าวอลต์ — path เดิมใช้ได้เหมือนเดิม · ตอนล็อกเปิดไม่ได้และถูกซ่อน");
        println!("  • ของเดิมเก็บสำรองไว้ (ไม่เข้ารหัส) จนกว่าจะสั่ง ccrm lock-cleanup");
        println!("  • ย้ายคืนได้ทีละโฟลเดอร์: เปิด ccrm เลือกแชทแล้วกด Ctrl-E");
        println!("  • ปิดโปรแกรมที่เปิดโฟลเดอร์พวกนี้อยู่ก่อน (VS Code, Explorer, AI) ไม่งั้นอันนั้นจะถูกข้าม");
        if !yes(&read_host("ย้ายเลยไหม? พิมพ์ y แล้วกด Enter (กด Enter เฉยๆ = ยกเลิก)")) {
            println!("ยกเลิก — ไม่ได้แตะอะไร");
            return 0;
        }
        let (mut ok, mut fail) = (0, vec![]);
        for (i, c) in list_.iter().enumerate() {
            println!();
            println!("[{}/{}] {}", i + 1, list_.len(), show(ctx, &c.path));
            let st = state(ctx, &c.path, vl);
            if st != "ok" {
                println!("  ย้ายไปพร้อมโฟลเดอร์แม่แล้ว / ไม่ต้องย้าย ({})", st);
                ok += 1;
                continue;
            }
            if project_in(ctx, &c.path, vl, "go") {
                ok += 1;
            } else {
                fail.push(c.path.clone());
            }
        }
        println!();
        if fail.is_empty() {
            println!("✓ เสร็จครบ {} โฟลเดอร์", ok);
        } else {
            println!("! สำเร็จ {} จาก {} — ไม่สำเร็จ (ของเดิมไม่ถูกแตะ ดูเหตุผลข้างบน):", ok, list_.len());
            for f in &fail {
                println!("  • {}", show(ctx, f));
            }
        }
        0
    }

    // ---------------- ccrm lock-cleanup ----------------
    pub fn cleanup(ctx: &Ctx) -> i32 {
        let pb = plain_backup(ctx);
        if !pb.exists() {
            println!("ไม่มีข้อมูลสำรองค้าง");
            return 0;
        }
        if ctx.vault_letter().is_none() {
            println!("ปลดล็อกวอลต์ก่อน (ให้แน่ใจว่ารหัสใช้ได้) แล้วค่อยลบ");
            return 0;
        }
        let eb = pb.join("ext-backups.txt");
        let ext: Vec<String> = if eb.exists() { read_lines(&eb).into_iter().filter(|l| l.to_lowercase().contains(".ccrm-plain-") && Path::new(l).exists()).collect() } else { vec![] };
        let mut names: Vec<String> = fs::read_dir(&pb).map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        names.sort_by_key(|n| n.to_lowercase());
        for n in names.iter().filter(|n| n.as_str() != "ext-backups.txt") {
            println!("  {}", n);
        }
        for e in &ext {
            println!("  {}", e);
        }
        if !yes(&read_host("ลบสำเนาเดิมที่ไม่เข้ารหัสทั้งหมดนี้? (ข้อมูลในวอลต์ยังอยู่ครบ) พิมพ์ y แล้วกด Enter (กด Enter เฉยๆ = ยกเลิก)")) {
            println!("ยกเลิก");
            return 0;
        }
        for e in &ext {
            rm_rf(Path::new(e));
        }
        rm_rf(&pb);
        println!("ลบแล้ว");
        0
    }
}
