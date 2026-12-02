// phase 5: ตั้งค่า/รีเซ็ตวอลต์ — mac พอร์ตจาก _vault_setup / _vault_reset / _vault_adopt / _vault_ext_links /
// _show_pending / _close_ai / _install_wrappers ทีละบรรทัด (ข้อความ/ลำดับ/exit code เหมือนสคริปต์)
// Windows: lock-setup / lock-reset ยังให้สคริปต์ทำ (ติดตั้ง VeraCrypt + สร้าง container + ย้ายข้อมูล) แล้วตัวนี้
// ตั้ง task ล็อกอัตโนมัติให้เรียก ccrm.exe ต่อ
#[cfg(not(windows))]
pub use mac::{adopt, reset, setup};

/// Windows: ให้สคริปต์ทำ lock-setup / lock-reset (คืน exit code) — สำเร็จแล้วตั้ง task ให้เรียกตัว exe
#[cfg(windows)]
pub fn via_script(ctx: &crate::ctx::Ctx, cmd: &str) -> i32 {
    crate::win::init();
    let rc = crate::legacy_cmd(ctx).arg(cmd).status().ok().and_then(|s| s.code()).unwrap_or(1);
    if crate::auto::task_exists() {
        crate::auto::set_sleep_task(true, true, true);
    }
    rc
}

#[cfg(windows)]
pub fn setup(ctx: &crate::ctx::Ctx) -> i32 {
    via_script(ctx, "lock-setup")
}

#[cfg(windows)]
pub fn reset(ctx: &crate::ctx::Ctx) -> i32 {
    via_script(ctx, "lock-reset")
}

#[cfg(not(windows))]
mod mac {
    use crate::ctx::{p2s, Ctx};
    use crate::proj::mac::{df_k, du_k, tree_sig};
    use crate::vault::mac::{attach_at, img, mounted, proc_lines, read_pw, tty_line, vault_links_adopt, yes};
    use std::fs;
    use std::io::Write;
    use std::os::unix::fs::{symlink, PermissionsExt};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    const LINKS: [&str; 4] = [".codex", ".kimi-code", ".gemini", ".claude.json"];
    const EXT_VARS: [(&str, &str, &str, &str); 2] = [("CLAUDE_CONFIG_DIR", ".claude", "ext-claude", "Claude"), ("CODEX_HOME", ".codex", "ext-codex", "Codex")];

    fn is_mac() -> bool {
        cfg!(target_os = "macos")
    }

    fn ts() -> String {
        chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
    }

    fn flush() {
        let _ = std::io::stdout().flush();
    }

    fn is_link(p: &Path) -> bool {
        fs::symlink_metadata(p).map(|m| m.file_type().is_symlink()).unwrap_or(false)
    }

    /// [[ -e p ]] (ตามลิงก์)
    fn exists(p: &Path) -> bool {
        p.exists()
    }

    fn rm_rf(p: &Path) {
        if fs::symlink_metadata(p).map(|m| m.is_dir()).unwrap_or(false) {
            let _ = fs::remove_dir_all(p);
        } else {
            let _ = fs::remove_file(p);
        }
    }

    fn chmod(p: &Path, m: u32) {
        let _ = fs::set_permissions(p, fs::Permissions::from_mode(m));
    }

    fn mv(a: &Path, b: &Path) -> bool {
        Command::new("mv").arg(a).arg(b).status().map(|s| s.success()).unwrap_or(false)
    }

    fn ditto(a: &Path, b: &Path) -> bool {
        Command::new("ditto").arg(a).arg(b).status().map(|s| s.success()).unwrap_or(false)
    }

    fn detach_quiet(mp: &Path) {
        let _ = Command::new("hdiutil").arg("detach").arg(mp).arg("-quiet").status();
    }

    /// du -sh p | cut -f1
    fn du_sh(p: &Path) -> String {
        let o = Command::new("du").arg("-sh").arg(p).stderr(Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        o.lines().next().and_then(|l| l.split('\t').next()).unwrap_or("").to_string()
    }

    /// df -h p | awk 'NR==2 {print $4}'
    fn df_h(p: &Path) -> String {
        let o = Command::new("df").arg("-h").arg(p).stderr(Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        o.lines().nth(1).and_then(|l| l.split_whitespace().nth(3)).unwrap_or("").to_string()
    }

    fn not_from_claude(msg: &str) -> bool {
        if std::env::var_os("CLAUDECODE").map(|v| !v.is_empty()).unwrap_or(false) {
            println!("{}", msg);
            return false;
        }
        true
    }

    fn ask(prompt: &str) -> String {
        print!("{}", prompt);
        flush();
        tty_line()
    }

    // ---------------- _vault_adopt ----------------
    /// ย้าย src (ไฟล์/โฟลเดอร์จริงใน HOME) เข้าวอลต์ที่ dst — copy → เทียบ → ของเดิมย้ายไปที่สำรอง ไม่ลบ
    /// ext (ที่เก็บนอก HOME) — ของเดิมเปลี่ยนชื่อไว้ข้างๆ แทน แล้วจดไว้ให้ lock-cleanup ลบ
    pub fn adopt(ctx: &Ctx, src: &Path, dst: &Path, ext: bool) -> bool {
        let ss = p2s(src);
        if !ditto(src, dst) {
            println!("  ✗ copy {} ไม่สำเร็จ ไม่แตะของเดิม", ss);
            rm_rf(dst);
            return false;
        }
        let s1 = tree_sig(&ss);
        let s2 = tree_sig(&p2s(dst));
        if s1 != s2 {
            println!("  ✗ {} copy ไม่ครบ ({} {} ≠ {} {}) ไม่แตะของเดิม", ss, s1.0, s1.1, s2.0, s2.1);
            rm_rf(dst);
            return false;
        }
        let bk = ctx.home.join(".ccrm-plain-backup");
        let _ = fs::create_dir_all(&bk);
        chmod(&bk, 0o700);
        if ext {
            let old = PathBuf::from(format!("{}.ccrm-plain-{}", ss, ts()));
            if !mv(src, &old) {
                println!("  ✗ เปลี่ยนชื่อ {} ไม่ได้ ไม่แตะของเดิม", ss);
                rm_rf(dst);
                return false;
            }
            if symlink(dst, src).is_err() {
                mv(&old, src);
                rm_rf(dst);
                println!("  ✗ สร้าง symlink ที่ {} ไม่ได้ คืนของเดิมแล้ว", ss);
                return false;
            }
            crate::list::append(&bk.join("ext-backups.txt"), &p2s(&old));
            println!("  ✓ ย้าย {} เข้าวอลต์แล้ว ({} ไฟล์)", ss, s1.0);
            return true;
        }
        let base = src.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        mv(src, &bk.join(format!("{}.{}", base, ts())));
        println!("  ✓ ย้าย ~/{} เข้าวอลต์แล้ว ({} ไฟล์)", base, s1.0);
        true
    }

    // ---------------- _ext_dirs / _ext_size / _vault_ext_links ----------------
    /// ที่เก็บที่ตั้งตัวแปรให้ไปอยู่นอกที่ปกติ (และยังไม่ได้ย้าย): (path, ชื่อในวอลต์, ชื่อแสดง)
    fn ext_dirs(ctx: &Ctx) -> Vec<(PathBuf, &'static str, &'static str)> {
        let home = p2s(&ctx.home);
        let mp = p2s(&ctx.vault_mp());
        let mut v = Vec::new();
        for (var, def, inner, label) in EXT_VARS {
            let Some(mut p) = std::env::var(var).ok().filter(|s| !s.is_empty()) else { continue };
            if let Some(r) = p.strip_prefix("~/") {
                p = format!("{}/{}", home, r);
            }
            while p.ends_with('/') && p != "/" {
                p.pop();
            }
            if p == format!("{}/{}", home, def) || p == mp || p.starts_with(&format!("{}/", mp)) {
                continue;
            }
            let pp = PathBuf::from(&p);
            if !pp.is_dir() || is_link(&pp) {
                continue;
            }
            v.push((pp, inner, label));
        }
        v
    }

    fn ext_size(ctx: &Ctx) -> u64 {
        ext_dirs(ctx).iter().map(|(p, _, _)| du_k(&p2s(p))).sum()
    }

    fn vault_ext_links(ctx: &Ctx) {
        let mp = ctx.vault_mp();
        for (p, inner, _) in ext_dirs(ctx) {
            if exists(&mp.join(inner)) {
                println!("  ! มี {} ในวอลต์อยู่แล้ว ไม่แตะ {} — รวมเองแล้วรัน ccrm lock-setup ใหม่", inner, p2s(&p));
                continue;
            }
            adopt(ctx, &p, &mp.join(inner), true);
        }
    }

    // ---------------- _show_pending ----------------
    fn show_pending(ctx: &Ctx, title: &str) {
        let mut any = false;
        if !title.is_empty() {
            println!("{}", title);
        }
        let mp = ctx.vault_mp();
        if !ctx.vault_configured() && mp.is_dir() && !mounted(ctx) {
            println!("  • {:<7} {}", "Claude", du_sh(&mp));
            any = true;
        }
        for name in LINKS {
            let p = ctx.home.join(name);
            if !exists(&p) || is_link(&p) {
                continue;
            }
            let label = match name {
                ".codex" => "Codex",
                ".kimi-code" => "Kimi",
                ".gemini" => "Gemini",
                _ => "ตั้งค่า Claude",
            };
            println!("  • {:<7} {}", label, du_sh(&p));
            any = true;
        }
        for (p, _, label) in ext_dirs(ctx) {
            println!("  • {:<7} {}  ({})", label, du_sh(&p), p2s(&p));
            any = true;
        }
        if !any {
            println!("  (ไม่มี — ทุกอย่างอยู่ในวอลต์แล้ว)");
        }
    }

    // ---------------- _close_ai ----------------
    fn pids(v: &[String]) -> Vec<i32> {
        v.iter().filter_map(|s| s.parse().ok()).collect()
    }

    fn close_ai(cmd: &str) -> bool {
        let running = crate::auto::ai_pids();
        if running.is_empty() {
            return true;
        }
        println!("AI CLI ยังเปิดอยู่ (ต้องปิดก่อน ไม่งั้นย้ายไฟล์ที่มันเปิดค้างไม่ได้):");
        for l in proc_lines(&pids(&running)) {
            println!("{}", l);
        }
        if !yes(&ask("ให้ปิดโปรแกรมพวกนี้ให้เลยไหม? (แชทไม่หาย resume ต่อได้) พิมพ์ y แล้วกด Enter (กด Enter เฉยๆ = ยกเลิก): ")) {
            println!("ยกเลิก — ปิดเองแล้วรัน ccrm {} ใหม่", cmd);
            return false;
        }
        for p in pids(&running) {
            unsafe {
                libc::kill(p, libc::SIGTERM);
            }
        }
        let mut left = Vec::new();
        for _ in 0..10 {
            left = crate::auto::ai_pids();
            if left.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        if !left.is_empty() {
            println!("ยังปิดไม่หมด:");
            for l in proc_lines(&pids(&left)) {
                println!("{}", l);
            }
            println!("ปิดเองแล้วรัน ccrm {} ใหม่", cmd);
            return false;
        }
        println!("  ✓ ปิดแล้ว");
        true
    }

    // ---------------- _install_wrappers ----------------
    fn install_wrappers(ctx: &Ctx) {
        let d = ctx.home.join(".local/bin");
        let _ = fs::create_dir_all(&d);
        let _ = fs::write(d.join("claude-lock"), "#!/bin/sh\nexec \"$HOME/.local/bin/ccrm\" lock \"$@\"\n");
        let _ = fs::write(d.join("claude-unlock"), "#!/bin/sh\nexec \"$HOME/.local/bin/ccrm\" unlock \"$@\"\n");
        for f in ["claude-lock", "claude-unlock"] {
            let p = d.join(f);
            let m = fs::metadata(&p).map(|m| m.permissions().mode()).unwrap_or(0o644);
            chmod(&p, m | 0o111);
        }
        let re = regex::Regex::new(r"^[[:space:]]*(alias claude-(un)?lock=|claude-(un)?lock\(\))").unwrap();
        for rc in [".zshrc", ".bashrc", ".bash_profile"] {
            let p = ctx.home.join(rc);
            if let Ok(s) = fs::read_to_string(&p) {
                if s.lines().any(|l| re.is_match(l)) {
                    println!("  ! {} มี alias/function claude-lock/claude-unlock เดิมอยู่ — มันจะบังคำสั่งใหม่ ลบหรือ comment ออกแล้วเปิด terminal ใหม่", p2s(&p));
                }
            }
        }
    }

    // ---------------- _vault_reset ----------------
    pub fn reset(ctx: &Ctx) -> i32 {
        if !is_mac() {
            println!("ใช้ได้แค่ macOS");
            return 1;
        }
        if !ctx.vault_configured() {
            println!("ยังไม่ได้ตั้งค่าล็อก — พิมพ์ ccrm lock-setup");
            return 1;
        }
        if !not_from_claude("รันจาก terminal ปกติ — ห้ามรันจากใน Claude Code") {
            return 1;
        }
        if !close_ai("lock-reset") {
            return 1;
        }
        let vimg = img(ctx);
        let old = PathBuf::from(format!("{}.forgotten-{}", p2s(&vimg), ts()));
        let mp = ctx.vault_mp();
        let home = p2s(&ctx.home);
        println!();
        println!("⚠ รีเซ็ตวอลต์ (ลืมรหัสผ่าน)");
        println!("  ข้อมูลในวอลต์เดิม ({}) จะเปิดไม่ได้อีก: session ประวัติแชท การล็อกอินของ Claude/Codex/Kimi/Gemini", du_sh(&vimg).trim());
        println!("  และทุกอย่างที่เก็บไว้ใน ~/.claude");
        let olds = p2s(&old);
        println!("  ไม่ลบทิ้ง — เปลี่ยนชื่อเก็บไว้ที่ ~{} (นึกรหัสออกยังเปิดได้)", olds.strip_prefix(&home).unwrap_or(&olds));
        if ctx.home.join(".ccrm-plain-backup").is_dir() {
            println!("  มีสำเนาเดิมแบบไม่เข้ารหัสอยู่ที่ ~/.ccrm-plain-backup — กู้บางส่วนจากตรงนั้นได้ (อย่าเพิ่งสั่ง lock-cleanup)");
        }
        println!("  หลังรีเซ็ตต้องล็อกอิน CLI ทุกตัวใหม่");
        if mp.join("projects-code").is_dir() {
            println!("  ⚠ โฟลเดอร์โปรเจกต์ที่ย้ายเข้าวอลต์ไว้ (ccrm lock-status) จะเปิดไม่ได้ด้วย");
        }
        let ans = ask("ยืนยัน พิมพ์ รีเซ็ต (หรือ reset) แล้วกด Enter: ");
        if ans != "รีเซ็ต" && ans != "reset" {
            println!("ยกเลิก — ไม่ได้แตะอะไร");
            return 1;
        }
        if mounted(ctx) && crate::vault::lock(ctx, true) != 0 {
            println!("ล็อกวอลต์ไม่ได้ — ยังไม่รีเซ็ต");
            return 1;
        }
        if !mv(&vimg, &old) {
            println!("เปลี่ยนชื่ออิมเมจไม่ได้ — ยกเลิก");
            return 1;
        }
        // ลิงก์ที่ชี้เข้าวอลต์เดิม — ถอดออก (ของจริงอยู่ในอิมเมจที่เก็บไว้ ไม่ได้ลบอะไร)
        let inner_of = [(".codex", "codex-data"), (".kimi-code", "kimi-data"), (".gemini", "gemini-data"), (".claude.json", "claude.json")];
        for (name, inner) in inner_of {
            let src = ctx.home.join(name);
            if is_link(&src) && fs::read_link(&src).map(|t| p2s(&t)).unwrap_or_default() == p2s(&mp.join(inner)) {
                // ทิ้งของว่างไว้แทน — setup ย้ายเข้าวอลต์ใหม่ ไม่งั้น CLI จะสร้างข้อมูลไว้ข้างนอก
                let _ = fs::remove_file(&src);
                if name.ends_with(".json") {
                    let _ = fs::write(&src, "{}\n");
                } else {
                    let _ = fs::create_dir_all(&src);
                }
            }
        }
        for (var, _, inner, _) in EXT_VARS {
            let mut p = std::env::var(var).unwrap_or_default();
            if p.ends_with('/') {
                p.pop();
            }
            let pp = Path::new(&p);
            if !p.is_empty() && is_link(pp) && fs::read_link(pp).map(|t| p2s(&t)).unwrap_or_default() == p2s(&mp.join(inner)) {
                let _ = fs::remove_file(pp);
                let _ = fs::create_dir_all(pp);
            }
        }
        chmod(&mp, 0o700);
        println!("  ✓ เก็บวอลต์เดิมแล้ว — ตั้งรหัสใหม่ต่อเลย");
        println!();
        setup(ctx)
    }

    /// ของที่ยังอยู่นอกวอลต์ (KB) — ~/.codex ฯลฯ ที่ยังเป็นของจริง
    fn links_pending_k(ctx: &Ctx) -> u64 {
        LINKS
            .iter()
            .map(|n| ctx.home.join(n))
            .filter(|p| exists(p) && !is_link(p))
            .map(|p| du_k(&p2s(&p)))
            .sum()
    }

    // ---------------- _vault_setup ----------------
    pub fn setup(ctx: &Ctx) -> i32 {
        if !is_mac() {
            println!("ตั้งค่าล็อกยังรองรับแค่ macOS (Windows กำลังทำ)");
            return 1;
        }
        if !not_from_claude("รันจาก terminal ปกติ — ห้ามรันจากใน Claude Code (มันเปิดไฟล์ที่ต้องย้ายอยู่)") {
            return 1;
        }
        if !close_ai("lock-setup") {
            return 1;
        }
        let mp = ctx.vault_mp();
        let vimg = img(ctx);
        if ctx.vault_configured() {
            println!("เจอวอลต์เดิมในเครื่องแล้ว — ใช้ต่อ (ไม่สร้างใหม่ ข้อมูลในวอลต์ไม่ถูกแตะ)");
            show_pending(ctx, "ข้อมูลที่ยังอยู่นอกวอลต์ จะย้ายเข้าไปให้:");
            if !mounted(ctx) && crate::vault::unlock(ctx) != 0 {
                return 1;
            }
        } else {
            let writable = || {
                let c = std::ffi::CString::new(p2s(&mp)).unwrap_or_default();
                unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 }
            };
            if mounted(ctx) || (mp.is_dir() && !writable()) {
                println!("~/.claude เป็น mount อื่นอยู่หรือเขียนไม่ได้ — ตั้งค่าไม่ได้");
                return 1;
            }
            let mut need = if exists(&mp) { du_k(&p2s(&mp)) } else { 0 };
            need += links_pending_k(ctx);
            need += ext_size(ctx);
            let avail = df_k(&ctx.home);
            println!("🔐 ตั้งค่าล็อก session ด้วยรหัสผ่าน");
            println!("จะเก็บ session และการล็อกอินของ Claude/Codex/Kimi/Gemini ไว้ในที่เก็บเข้ารหัส (AES-256)");
            println!("ไม่ต้องย้ายอะไรเอง — session เดิมทั้งหมดจะถูกย้ายเข้าไปให้อัตโนมัติ ใช้ต่อได้เหมือนเดิม:");
            show_pending(ctx, "");
            println!("  ที่ว่างในเครื่อง: {}", df_h(&ctx.home));
            if avail < need + 1048576 {
                println!("ที่ว่างไม่พอ (ต้องมากกว่าข้อมูล + 1 GB)");
                return 1;
            }
            println!();
            println!("⚠ ลืมรหัสผ่าน = ข้อมูล session ทั้งหมดหายถาวร กู้ไม่ได้ (ไม่มีใครช่วยได้)");
            if !yes(&ask("เริ่มเลยไหม? พิมพ์ y แล้วกด Enter (กด Enter เฉยๆ = ยกเลิก): ")) {
                println!("ยกเลิก");
                return 1;
            }
            let pw = loop {
                let pw = read_pw("ตั้งรหัสผ่าน (อย่างน้อย 8 ตัว): ");
                if pw.chars().count() < 8 {
                    println!("สั้นไป");
                    continue;
                }
                let pw2 = read_pw("พิมพ์ซ้ำอีกครั้ง: ");
                if pw == pw2 {
                    break pw;
                }
                println!("ไม่ตรงกัน ลองใหม่");
            };
            if let Some(d) = vimg.parent() {
                let _ = fs::create_dir_all(d);
            }
            println!("สร้างวอลต์...");
            flush();
            let ok = Command::new("hdiutil")
                .args(["create", "-quiet", "-encryption", "AES-256", "-stdinpass", "-type", "SPARSEBUNDLE", "-fs", "APFS", "-volname", "ccrm-vault", "-size", "500g"])
                .arg(&vimg)
                .stdin(Stdio::piped())
                .spawn()
                .and_then(|mut c| {
                    if let Some(mut si) = c.stdin.take() {
                        let mut b = pw.clone().into_bytes();
                        b.push(0);
                        let _ = si.write_all(&b);
                    }
                    c.wait()
                })
                .map(|s| s.success())
                .unwrap_or(false);
            if !ok {
                println!("สร้างอิมเมจไม่สำเร็จ");
                return 1;
            }
            if mp.is_dir() {
                let tmp_mp = ctx.home.join(".ccrm-vault-mnt");
                let _ = fs::create_dir_all(&tmp_mp);
                if !attach_at(ctx, &tmp_mp, pw.clone()) {
                    println!("mount ไม่สำเร็จ ข้อมูลเดิมไม่ถูกแตะ");
                    return 1;
                }
                println!("ย้าย ~/.claude ...");
                flush();
                if !ditto(&mp, &tmp_mp) {
                    detach_quiet(&tmp_mp);
                    println!("copy ไม่สำเร็จ ข้อมูลเดิมไม่ถูกแตะ");
                    return 1;
                }
                if tree_sig(&p2s(&mp)) != tree_sig(&p2s(&tmp_mp)) {
                    detach_quiet(&tmp_mp);
                    println!("copy ไม่ครบ ข้อมูลเดิมไม่ถูกแตะ — รันใหม่ได้");
                    return 1;
                }
                detach_quiet(&tmp_mp);
                let _ = fs::remove_dir(&tmp_mp);
                let bk = ctx.home.join(".ccrm-plain-backup");
                let _ = fs::create_dir_all(&bk);
                chmod(&bk, 0o700);
                mv(&mp, &bk.join(format!(".claude.{}", ts())));
                println!("  ✓ ย้าย ~/.claude เข้าวอลต์แล้ว");
            }
            let _ = fs::create_dir_all(&mp);
            chmod(&mp, 0o700);
            if !attach_at(ctx, &mp, pw) {
                println!("mount ไม่สำเร็จ");
                return 1;
            }
        }
        // วอลต์เดิมอาจเล็ก (เพดานตอนสร้าง) — เช็คที่ว่างในวอลต์ก่อนย้ายของเข้า ไม่ให้เต็มระหว่างใช้งาน
        let pend = links_pending_k(ctx) + ext_size(ctx);
        let vfree = df_k(&mp);
        if pend > 0 && vfree < pend + 524288 {
            println!("ที่ว่างในวอลต์ไม่พอ: ต้องย้าย {} MB แต่วอลต์ว่าง {} MB (ต้องเหลือเผื่อ 512 MB)", pend / 1024, vfree / 1024);
            println!("ขยายอิมเมจก่อน: hdiutil resize -size <ขนาดใหม่> \"{}\" (ต้องล็อกก่อน) แล้วรัน ccrm lock-setup ใหม่", p2s(&vimg));
            return 1;
        }
        vault_links_adopt(ctx, true);
        vault_ext_links(ctx);
        // cache ชื่อ session (ข้อความแรกของแต่ละแชท) ต้องอยู่ในวอลต์ด้วย
        let _ = fs::create_dir_all(mp.join(".ccrm"));
        let lc = ctx.home.join(".cache/ccrm-labels2.tsv");
        if lc.is_file() {
            mv(&lc, &mp.join(".ccrm/labels2.tsv"));
        }
        install_wrappers(ctx);
        crate::auto::lock_auto(ctx, true);
        println!();
        println!("เสร็จแล้ว 🔓 ตอนนี้ปลดล็อกอยู่");
        println!("  ล็อก: claude-lock (หรือ ccrm lock, Ctrl-L ใน ccrm) · ปลดล็อก: claude-unlock หรือแค่เปิด ccrm");
        println!("  โฟลเดอร์โปรเจกต์ไม่ได้ย้ายอัตโนมัติ — สั่ง ccrm lock-projects เพื่อติ๊กเลือกย้ายเข้าวอลต์ทีเดียวหลายอัน");
        if ctx.home.join(".ccrm-plain-backup").is_dir() {
            println!("  ⚠ ข้อมูลเดิมแบบไม่เข้ารหัสยังอยู่ที่ ~/.ccrm-plain-backup — ลองใช้งานให้แน่ใจแล้วสั่ง ccrm lock-cleanup");
        }
        0
    }
}
