// phase 5: ตั้งค่า/รีเซ็ตวอลต์ — mac พอร์ตจาก _vault_setup / _vault_reset / _vault_adopt / _vault_ext_links /
// _show_pending / _close_ai / _install_wrappers ทีละบรรทัด (ข้อความ/ลำดับ/exit code เหมือนสคริปต์)
// Windows (0.6.0): พอร์ตจาก Invoke-VaultSetup / Invoke-VaultReset / Sync-VaultLinks -adopt / Move-ExtDirs /
// Show-Pending / Close-AiProcs / Install-VaultWrappers — ติดตั้ง VeraCrypt ยังเป็น PowerShell ฝังในตัว
// (ตรวจลายเซ็น Authenticode + แก้ MSI arm64 ผ่าน COM) task ล็อกอัตโนมัติตั้งให้เรียก ccrm.exe
#[cfg(not(windows))]
pub use mac::{adopt, reset, setup};
#[cfg(windows)]
pub use win::{adopt_dir, reset, setup};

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

#[cfg(windows)]
mod win {
    use crate::ctx::{p2s, same_path, Ctx};
    use crate::list::fmt_size;
    use crate::proj::win::{free_bytes, mk_junction, rm_rf, tree_sig};
    use crate::vault::win::{ai_procs, is_junction, link_target, read_host, read_pw, run_ps, stop, vc_exe, vc_mount, yes, free_letter};
    use std::fs;
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::thread::sleep;
    use std::time::Duration;

    const LINKS: [(&str, &str); 4] = [(".claude", "claude"), (".codex", "codex-data"), (".kimi-code", "kimi-data"), (".gemini", "gemini-data")];
    // ตัวแปรที่ย้ายที่เก็บของค่ายไปไว้ที่อื่น ($extVars): ชื่อ, ที่ปกติ, ชื่อในวอลต์, ป้าย
    const EXT_VARS: [(&str, &str, &str, &str); 2] = [("CLAUDE_CONFIG_DIR", ".claude", "ext-claude", "Claude"), ("CODEX_HOME", ".codex", "ext-codex", "Codex")];
    const GB: u64 = 1 << 30;

    fn ts() -> String {
        chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
    }

    fn flush() {
        let _ = std::io::stdout().flush();
    }

    fn plain_backup(ctx: &Ctx) -> PathBuf {
        ctx.home.join(".ccrm-plain-backup")
    }

    /// Get-Item -Force ได้ (มีอยู่ ไม่ตามลิงก์)
    fn present(p: &Path) -> bool {
        fs::symlink_metadata(p).is_ok()
    }

    /// Get-DirSize — ไม่เดินเข้า junction
    fn dir_size(p: &Path) -> u64 {
        tree_sig(p).1
    }

    // ---------------- Get-EnvValue: Process → User → Machine ----------------
    fn expand(s: &str) -> String {
        let mut out = String::new();
        let mut rest = s;
        while let Some(a) = rest.find('%') {
            let Some(b) = rest[a + 1..].find('%') else { break };
            let name = &rest[a + 1..a + 1 + b];
            out.push_str(&rest[..a]);
            match std::env::var(name) {
                Ok(v) if !name.is_empty() => out.push_str(&v),
                _ => out.push_str(&rest[a..a + b + 2]),
            }
            rest = &rest[a + b + 2..];
        }
        out.push_str(rest);
        out
    }

    fn reg_value(root: windows_sys::Win32::System::Registry::HKEY, sub: &str, name: &str) -> Option<String> {
        use windows_sys::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_SZ};
        let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (ws, wn) = (w(sub), w(name));
        let mut buf = vec![0u16; 4096];
        let mut sz = (buf.len() * 2) as u32;
        // RRF_RT_REG_SZ: ค่า REG_EXPAND_SZ ถูกขยาย %VAR% ให้เอง
        let rc = unsafe { RegGetValueW(root, ws.as_ptr(), wn.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut sz) };
        if rc != 0 {
            return None;
        }
        let n = (sz as usize / 2).min(buf.len());
        let v = String::from_utf16_lossy(&buf[..n]).trim_end_matches('\0').to_string();
        Some(v).filter(|s| !s.is_empty())
    }

    pub(crate) fn env_value(name: &str) -> Option<String> {
        use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        let v = std::env::var(name)
            .ok()
            .filter(|s| !s.is_empty())
            .map(|s| expand(&s))
            .or_else(|| reg_value(HKEY_CURRENT_USER, "Environment", name))
            .or_else(|| reg_value(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment", name))?;
        let v = v.trim_end_matches(['\\', '/']).to_string();
        Some(v).filter(|s| !s.is_empty())
    }

    // ---------------- Get-ExtDirs ----------------
    struct Ext {
        path: String,
        inner: &'static str,
        label: &'static str,
    }

    /// ที่เก็บที่ตั้งตัวแปรให้ไปอยู่นอกที่ปกติ และยังเป็นโฟลเดอร์จริง (ยังไม่ได้ย้าย)
    fn ext_dirs(ctx: &Ctx) -> Vec<Ext> {
        let vl = ctx.vault_letter();
        let mut out = vec![];
        for (v, def, inner, label) in EXT_VARS {
            let Some(p) = env_value(v) else { continue };
            if same_path(&p, &p2s(&ctx.home.join(def))) {
                continue;
            }
            if let Some(l) = vl {
                if crate::ctx::starts_with_ci(&p, &format!("{}:\\", l)) {
                    continue;
                }
            }
            let Ok(m) = fs::symlink_metadata(&p) else { continue };
            if !m.is_dir() || m.file_type().is_symlink() {
                continue;
            }
            out.push(Ext { path: p, inner, label });
        }
        out
    }

    // ---------------- Show-Pending ----------------
    fn show_pending(ctx: &Ctx, title: &str) {
        if !title.is_empty() {
            println!("{}", title);
        }
        let mut any = false;
        for ((k, _), label) in LINKS.iter().zip(["Claude", "Codex", "Kimi", "Gemini"]) {
            let p = ctx.home.join(k);
            if present(&p) && !is_junction(&p) {
                println!("  • {:<7} {}B", label, fmt_size(dir_size(&p)));
                any = true;
            }
        }
        for e in ext_dirs(ctx) {
            println!("  • {:<7} {}B  ({})", e.label, fmt_size(dir_size(Path::new(&e.path))), e.path);
            any = true;
        }
        if !any {
            println!("  (ไม่มี — ทุกอย่างอยู่ในวอลต์แล้ว)");
        }
    }

    // ---------------- Close-AiProcs ----------------
    /// AI CLI ที่เปิดค้างถือไฟล์ในวอลต์อยู่ — ถามแล้วปิดให้ (cmd = ชื่อคำสั่งไว้บอกให้รันใหม่)
    fn close_ai(cmd: &str) -> bool {
        let ai = ai_procs();
        if ai.is_empty() {
            return true;
        }
        println!("AI CLI ยังเปิดอยู่ (ต้องปิดก่อน ไม่งั้นย้ายไฟล์ที่มันเปิดค้างไม่ได้):");
        for p in &ai {
            println!("  {} {}", p.id, p.name);
        }
        let ans = read_host("ให้ปิดโปรแกรมพวกนี้ให้เลยไหม? (แชทไม่หาย resume ต่อได้) พิมพ์ y แล้วกด Enter (กด Enter เฉยๆ = ยกเลิก)");
        if !yes(&ans) {
            println!("ยกเลิก — ปิดเองแล้วรัน ccrm {} ใหม่", cmd);
            return false;
        }
        stop(&ai);
        let mut left = vec![];
        for _ in 0..10 {
            left = ai_procs();
            if left.is_empty() {
                break;
            }
            sleep(Duration::from_millis(500));
        }
        if !left.is_empty() {
            println!("ยังปิดไม่หมด:");
            for p in &left {
                println!("  {} {}", p.id, p.name);
            }
            println!("ปิดเองแล้วรัน ccrm {} ใหม่", cmd);
            return false;
        }
        println!("  ✓ ปิดแล้ว");
        true
    }

    // ---------------- robocopy ----------------
    fn robocopy(src: &Path, dst: &str, merge: bool, log: Option<&Path>) -> i32 {
        let mut c = Command::new("robocopy");
        c.arg(src).arg(dst).arg("/E");
        if merge {
            c.arg("/XO");
        }
        c.args(["/COPY:DAT", "/XJ", "/R:1", "/W:1", "/NFL", "/NDL", "/NJH", "/NJS", "/NP"]);
        if let Some(l) = log {
            c.arg(format!("/UNILOG:{}", p2s(l)));
        }
        c.stdout(Stdio::null()).stderr(Stdio::null()).status().ok().and_then(|s| s.code()).unwrap_or(16)
    }

    /// บรรทัด ERROR ใน log ของ robocopy (UTF-16) + บรรทัดถัดไป — 3 อันแรก
    fn robocopy_errors(log: &Path) {
        let Ok(b) = fs::read(log) else { return };
        let u: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        let t = String::from_utf16_lossy(&u);
        let lines: Vec<&str> = t.trim_start_matches('\u{feff}').lines().map(|l| l.trim_end_matches('\r')).collect();
        let mut n = 0;
        for (i, l) in lines.iter().enumerate() {
            if !l.contains("ERROR") {
                continue;
            }
            println!("    {}", l.trim());
            if let Some(pc) = lines.get(i + 1) {
                println!("      {}", pc.trim());
            }
            n += 1;
            if n == 3 {
                break;
            }
        }
    }

    /// ไฟล์ใน src ที่ไม่มีใน dst (ตาม path สัมพัทธ์) — ไม่เดินเข้า junction
    fn missing(src: &Path, dst: &Path) -> usize {
        fn walk(s: &Path, d: &Path, n: &mut usize) {
            let Ok(rd) = fs::read_dir(s) else { return };
            for e in rd.flatten() {
                let Ok(m) = fs::symlink_metadata(e.path()) else { continue };
                if m.file_type().is_symlink() {
                    continue;
                }
                let to = d.join(e.file_name());
                if m.is_dir() {
                    walk(&e.path(), &to, n);
                } else if !to.exists() {
                    *n += 1;
                }
            }
        }
        let mut n = 0;
        walk(src, dst, &mut n);
        n
    }

    struct Moved {
        name: String,
        to: PathBuf,
    }

    fn restore_sandbox(src: &Path, moved: &[Moved]) {
        for m in moved {
            if fs::rename(&m.to, src.join(&m.name)).is_err() {
                println!("  ! คืน {} ไม่ได้ — อยู่ที่ {}", m.name, p2s(&m.to));
            }
        }
    }

    fn dirs_like(p: &Path, pre: &str) -> Vec<PathBuf> {
        let Ok(rd) = fs::read_dir(p) else { return vec![] };
        let mut v: Vec<PathBuf> = rd
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().to_lowercase().starts_with(pre) && fs::symlink_metadata(e.path()).map(|m| m.is_dir()).unwrap_or(false))
            .map(|e| e.path())
            .collect();
        v.sort();
        v
    }

    // ---------------- Sync-VaultLinks -adopt (ส่วนย้ายโฟลเดอร์จริงเข้าวอลต์) ----------------
    /// ย้าย ~\k (โฟลเดอร์จริง) เข้า dst — true = ย้ายแล้ว (ต่อด้วยทำ junction) · false = ข้าม (ไม่แตะของเดิม)
    pub fn adopt_dir(ctx: &Ctx, l: char, k: &str, src: &Path, dst: &str) -> bool {
        // v51: Codex sandbox (.sandbox*) ตั้ง ACL ให้ user sandbox — เราอ่านไม่ได้ (robocopy ERROR 5) · ไม่ใช่แชท
        // ย้ายไว้ ~\.codex-sandbox (rename ในไดรฟ์เดียวกัน ไม่ต้องอ่านไฟล์) แล้ว junction จากในวอลต์กลับไปหา
        let mut sb_moved: Vec<Moved> = vec![];
        if k == ".codex" {
            // v53: app-server-* = socket/pid ตอนรัน (ไฟล์ .sock copy ไม่ได้ ERROR 1920) — AI ปิดแล้ว ลบทิ้ง codex สร้างใหม่เอง
            for a in dirs_like(src, "app-server-") {
                rm_rf(&a);
                if present(&a) {
                    println!("  ! ลบ ~\\.codex\\{} ไม่ได้ (Codex ยังเปิดอยู่?) — ปิด Codex ทุกหน้าต่างแล้วลองใหม่", a.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
                }
            }
            let sb_home = ctx.home.join(".codex-sandbox");
            for sb in dirs_like(src, ".sandbox") {
                let name = sb.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let _ = fs::create_dir_all(&sb_home);
                let mut to = sb_home.join(&name);
                if present(&to) {
                    to = PathBuf::from(format!("{}.{}", p2s(&to), ts()));
                }
                match fs::rename(&sb, &to) {
                    Ok(_) => sb_moved.push(Moved { name, to }),
                    Err(e) => println!("  ! ย้าย ~\\.codex\\{} ออกไม่ได้: {}", name, e),
                }
            }
        }
        let s1;
        if Path::new(dst).exists() {
            // v49: มีทั้งข้างนอกและในวอลต์ — รวมเข้าวอลต์: ไฟล์ใหม่/ใหม่กว่าจากข้างนอกชนะ ไม่ลบอะไรในวอลต์
            // v50: บอกเหตุผลด้วย — ที่ว่างในวอลต์ไม่พอ / ไฟล์ถูกเปิดค้าง / สิทธิ์
            let need = dir_size(src);
            let free = free_bytes(&format!("{}:\\", l));
            if free > 0 && need > free {
                println!("  ✗ ที่ว่างในวอลต์ไม่พอ: ~\\{} ใช้ {}B แต่วอลต์เหลือ {}B — ไม่แตะของเดิม", k, fmt_size(need), fmt_size(free));
                println!("    ลบของไม่ใช้ใน ~\\{} (เช่น sessions เก่า) หรือขยายวอลต์ด้วย VeraCrypt แล้วรัน ccrm lock-setup ใหม่", k);
                restore_sandbox(src, &sb_moved);
                return false;
            }
            // v52: daemon release ของ codex ห้ามผสมเก่า/ใหม่ — ลบในวอลต์ให้ codex แตกใหม่
            if k == ".codex" {
                rm_rf(&Path::new(dst).join("packages").join("app-server-daemon"));
            }
            let rlog = std::env::temp_dir().join("ccrm-robocopy.log");
            let rc = robocopy(src, dst, true, Some(&rlog));
            if rc >= 8 {
                println!("  ✗ รวม ~\\{} เข้าวอลต์ไม่สำเร็จ (robocopy {}) ไม่แตะของเดิม — สาเหตุ:", k, rc);
                robocopy_errors(&rlog);
                println!("    บันทึกเต็มอยู่ที่ {}", p2s(&rlog));
                restore_sandbox(src, &sb_moved);
                return false;
            }
            let _ = fs::remove_file(&rlog);
            let miss = missing(src, Path::new(dst));
            if miss > 0 {
                println!("  ✗ รวม ~\\{} ไม่ครบ (ขาด {} ไฟล์) ไม่แตะของเดิม", k, miss);
                restore_sandbox(src, &sb_moved);
                return false;
            }
            s1 = tree_sig(src);
            println!("  ✓ รวม ~\\{} เข้าของเดิมในวอลต์แล้ว", k);
        } else {
            if robocopy(src, dst, false, None) >= 8 {
                println!("  ✗ copy ~\\{} ไม่สำเร็จ ไม่แตะของเดิม", k);
                restore_sandbox(src, &sb_moved);
                return false;
            }
            s1 = tree_sig(src);
            let s2 = tree_sig(Path::new(dst));
            if s1 != s2 {
                println!("  ✗ ~\\{} copy ไม่ครบ ({} {} ≠ {} {}) ไม่แตะของเดิม", k, s1.0, s1.1, s2.0, s2.1);
                rm_rf(Path::new(dst));
                restore_sandbox(src, &sb_moved);
                return false;
            }
        }
        let bk = plain_backup(ctx);
        let _ = fs::create_dir_all(&bk);
        if let Err(e) = fs::rename(src, bk.join(format!("{}.{}", k, ts()))) {
            // ของในวอลต์ครบแล้ว แต่ย้ายของเดิมไปสำรองไม่ได้ — ไม่ทำ junction (ไม่งั้นทับของเดิม)
            println!("  ✗ ย้าย ~\\{} ไปเก็บสำรองไม่ได้ ({}) — ปิดโปรแกรมที่เปิดโฟลเดอร์นี้แล้วรัน ccrm lock-setup ใหม่", k, e);
            return false;
        }
        for m in &sb_moved {
            let jl = Path::new(dst).join(&m.name);
            if !present(&jl) && !mk_junction(&jl, &p2s(&m.to)) {
                println!("  ! junction {} ไม่สำเร็จ — Codex จะตั้ง sandbox ใหม่เอง", m.name);
            }
        }
        println!("  ✓ ย้าย ~\\{} เข้าวอลต์แล้ว ({} ไฟล์)", k, s1.0);
        true
    }

    fn append_crlf(p: &Path, line: &str) {
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(p) {
            let _ = f.write_all(format!("{}\r\n", line).as_bytes());
        }
    }

    // ---------------- Move-ExtDirs ----------------
    /// ย้ายที่เก็บนอกที่ปกติเข้าวอลต์ — copy → เทียบ → ของเดิมเปลี่ยนชื่อไว้ข้างๆ → junction ที่เดิม
    fn move_ext_dirs(ctx: &Ctx, l: char) {
        for e in ext_dirs(ctx) {
            let src = PathBuf::from(&e.path);
            let dst = format!("{}:\\{}", l, e.inner);
            if Path::new(&dst).exists() {
                println!("  ! มี {} ในวอลต์อยู่แล้ว ไม่แตะ {} — รวมเองแล้วรัน ccrm lock-setup ใหม่", e.inner, e.path);
                continue;
            }
            if robocopy(&src, &dst, false, None) >= 8 {
                println!("  ✗ copy {} ไม่สำเร็จ ไม่แตะของเดิม", e.path);
                rm_rf(Path::new(&dst));
                continue;
            }
            let (s1, s2) = (tree_sig(&src), tree_sig(Path::new(&dst)));
            if s1 != s2 {
                println!("  ✗ {} copy ไม่ครบ ({} {} ≠ {} {}) ไม่แตะของเดิม", e.path, s1.0, s1.1, s2.0, s2.1);
                rm_rf(Path::new(&dst));
                continue;
            }
            let old = PathBuf::from(format!("{}.ccrm-plain-{}", e.path, ts()));
            if fs::rename(&src, &old).is_err() {
                println!("  ✗ เปลี่ยนชื่อ {} ไม่ได้ (มีโปรแกรมเปิดอยู่?) ไม่แตะของเดิม", e.path);
                rm_rf(Path::new(&dst));
                continue;
            }
            if !mk_junction(&src, &dst) {
                let _ = fs::rename(&old, &src);
                rm_rf(Path::new(&dst));
                println!("  ✗ สร้าง junction ที่ {} ไม่ได้ คืนของเดิมแล้ว", e.path);
                continue;
            }
            let bk = plain_backup(ctx);
            let _ = fs::create_dir_all(&bk);
            append_crlf(&bk.join("ext-backups.txt"), &p2s(&old));
            append_crlf(Path::new(&format!("{}:\\ext-links.txt", l)), &format!("{}|{}", e.path, e.inner));
            println!("  ✓ ย้าย {} เข้าวอลต์แล้ว ({} ไฟล์)", e.path, s1.0);
        }
    }

    // ---------------- Install-VaultWrappers ----------------
    fn install_wrappers(ctx: &Ctx) {
        let bin = ctx.home.join("bin");
        let _ = fs::create_dir_all(&bin);
        let _ = fs::write(bin.join("claude-lock.cmd"), "@echo off\r\ncall \"%~dp0ccrm.cmd\" lock %*\r\n");
        let _ = fs::write(bin.join("claude-unlock.cmd"), "@echo off\r\ncall \"%~dp0ccrm.cmd\" unlock %*\r\n");
    }

    // ---------------- Install-VeraCrypt (PowerShell ฝังในตัว — ทุกบรรทัดเหมือนสคริปต์) ----------------
    const VC_PS: &str = r#"
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
function Get-VcExe([string]$name) {
  foreach ($d in @("$env:ProgramFiles\VeraCrypt", "${env:ProgramFiles(x86)}\VeraCrypt")) {
    $p = Join-Path $d $name
    if (Test-Path -LiteralPath $p) { return $p }
  }
  return $null
}
function Install-VeraCrypt {
  if (Get-VcExe 'VeraCrypt.exe') { return $true }
  $arch = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
  $a = if ($arch -eq 'ARM64') { 'arm64' } else { 'x64' }
  $vcVer = '1.26.29'
  try {
    $w = & winget show -e --id IDRIX.VeraCrypt --disable-interactivity 2>$null | Out-String
    if ($w -match 'VeraCrypt_Setup_x64_([\d.]+)\.msi') { $vcVer = $matches[1] }
  } catch {}
  $curl = Get-Command curl.exe -ErrorAction SilentlyContinue
  $msi = $null
  foreach ($v in @($vcVer, '1.26.29') | Select-Object -Unique) {
    $name = "VeraCrypt_Setup_${a}_$v.msi"
    $out = [string](Join-Path $env:TEMP $name)
    foreach ($u in "https://github.com/veracrypt/VeraCrypt/releases/download/VeraCrypt_$v/$name", "https://launchpad.net/veracrypt/trunk/$v/+download/$name") {
      Write-Host "ดาวน์โหลด VeraCrypt $v ($a) จาก $(([uri]$u).Host) ..."
      Remove-Item -LiteralPath $out -Force -ErrorAction SilentlyContinue
      try {
        if ($curl) {
          & $curl.Source -fL --progress-bar --connect-timeout 20 --speed-time 30 --speed-limit 20000 -o $out $u
          if ($LASTEXITCODE -ne 0) { throw "curl exit $LASTEXITCODE" }
        } else {
          Invoke-WebRequest -UseBasicParsing -TimeoutSec 60 -Uri $u -OutFile $out
        }
        if ((Get-Item -LiteralPath $out).Length -gt 1MB) { $msi = $out; break }
      } catch { Write-Host "  ไม่สำเร็จ ($($_.Exception.Message)) — ลองแหล่งถัดไป" }
    }
    if ($msi) { break }
  }
  if (-not $msi) { Write-Host 'ดาวน์โหลด VeraCrypt ไม่สำเร็จทุกแหล่ง — เช็คเน็ตแล้วรัน ccrm lock-setup ใหม่'; return $false }
  $sig = Get-AuthenticodeSignature -FilePath $msi
  if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch 'CN=IDRIX') {
    Write-Host "ลายเซ็น VeraCrypt ไม่ถูกต้อง ($($sig.Status)) — ยกเลิกการติดตั้ง"
    Remove-Item -LiteralPath $msi -Force -ErrorAction SilentlyContinue
    return $false
  }
  if ($a -eq 'arm64') {
    $inst = New-Object -ComObject WindowsInstaller.Installer
    $si = $inst.GetType().InvokeMember('SummaryInformation', 'GetProperty', $null, $inst, @($msi, 1))
    $si.GetType().InvokeMember('Property', 'SetProperty', $null, $si, @(7, 'Arm64;1033'))
    $si.GetType().InvokeMember('Persist', 'InvokeMethod', $null, $si, $null)
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($si)
  }
  $msiArgs = "/i `"$msi`" /qn ACCEPTLICENSE=YES /norestart"
  $isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
  Write-Host 'กำลังติดตั้ง VeraCrypt (โปรแกรมเข้ารหัส) — ถ้ามีหน้าต่างถามสิทธิ์ ให้กด "ใช่/Yes" แล้วรอสักครู่ ...'
  try {
    if ($isAdmin) { $p = Start-Process msiexec.exe -ArgumentList $msiArgs -Wait -PassThru }
    else { $p = Start-Process msiexec.exe -ArgumentList $msiArgs -Verb RunAs -Wait -PassThru }
  } catch { Write-Host 'ไม่ได้กดอนุญาต — ยกเลิก'; return $false }
  Remove-Item -LiteralPath $msi -Force -ErrorAction SilentlyContinue
  if (-not (Get-VcExe 'VeraCrypt.exe')) { Write-Host "ติดตั้ง VeraCrypt ไม่สำเร็จ (exit $($p.ExitCode))"; return $false }
  return $true
}
if (Install-VeraCrypt) { exit 0 } else { exit 1 }
"#;

    fn install_vc() -> bool {
        if vc_exe().is_some() {
            return true;
        }
        run_ps(VC_PS, false) == 0 && vc_exe().is_some()
    }

    /// $env:CLAUDECODE — รันจากใน Claude Code
    fn in_claude() -> bool {
        std::env::var_os("CLAUDECODE").map(|v| !v.is_empty()).unwrap_or(false)
    }

    // ---------------- Invoke-VaultReset ----------------
    /// ลืมรหัส — เปลี่ยนชื่อคอนเทนเนอร์เก็บไว้ (นึกรหัสออกยังเปิดได้) แล้วตั้งวอลต์ใหม่ · สคริปต์ exit 0 เสมอ
    pub fn reset(ctx: &Ctx) -> i32 {
        crate::win::init();
        reset_impl(ctx);
        0
    }

    fn reset_impl(ctx: &Ctx) {
        if !ctx.vault_configured() {
            println!("ยังไม่ได้ตั้งค่าล็อก — พิมพ์ ccrm lock-setup");
            return;
        }
        if in_claude() {
            println!("รันจาก terminal ปกติ — ห้ามรันจากใน Claude Code");
            return;
        }
        if !close_ai("lock-reset") {
            return;
        }
        let vf = ctx.vault_file();
        let old = PathBuf::from(format!("{}.forgotten-{}", p2s(&vf), ts()));
        println!();
        println!("⚠ รีเซ็ตวอลต์ (ลืมรหัสผ่าน)");
        println!(
            "  ข้อมูลในวอลต์เดิม ({}B) จะเปิดไม่ได้อีก: session ประวัติแชท การล็อกอินของ Claude/Codex/Kimi/Gemini",
            fmt_size(fs::metadata(&vf).map(|m| m.len()).unwrap_or(0))
        );
        println!("  ไม่ลบทิ้ง — เปลี่ยนชื่อเก็บไว้ที่ {} (นึกรหัสออกยังเปิดได้)", p2s(&old));
        if plain_backup(ctx).exists() {
            println!("  มีสำเนาเดิมแบบไม่เข้ารหัสอยู่ที่ ~\\.ccrm-plain-backup — กู้บางส่วนจากตรงนั้นได้ (อย่าเพิ่งสั่ง lock-cleanup)");
        }
        println!("  หลังรีเซ็ตต้องล็อกอิน CLI ทุกตัวใหม่");
        let ans = read_host("ยืนยัน พิมพ์ รีเซ็ต (หรือ reset) แล้วกด Enter");
        if ans != "รีเซ็ต" && ans != "reset" {
            println!("ยกเลิก — ไม่ได้แตะอะไร");
            return;
        }
        if ctx.vault_letter().is_some() && crate::vault::lock(ctx, true) != 0 {
            println!("ล็อกวอลต์ไม่ได้ — ยังไม่รีเซ็ต");
            return;
        }
        if let Err(e) = fs::rename(&vf, &old) {
            println!("เปลี่ยนชื่อคอนเทนเนอร์ไม่ได้ — ยกเลิก ({})", e);
            return;
        }
        // junction ที่ชี้เข้าวอลต์เดิม — ถอดแค่ตัวลิงก์ ทิ้งโฟลเดอร์ว่างไว้แทน (setup ย้ายเข้าวอลต์ใหม่)
        for (k, _) in LINKS {
            let p = ctx.home.join(k);
            if is_junction(&p) {
                let _ = fs::remove_dir(&p);
                let _ = fs::create_dir_all(&p);
            }
        }
        let ext_re = regex::Regex::new(r"^[A-Za-z]:\\ext-").unwrap();
        for (v, ..) in EXT_VARS {
            let Some(p) = env_value(v) else { continue };
            let pp = Path::new(&p);
            if is_junction(pp) && ext_re.is_match(&link_target(pp)) {
                let _ = fs::remove_dir(pp);
                let _ = fs::create_dir_all(pp);
            }
        }
        println!("  ✓ เก็บวอลต์เดิมแล้ว — ตั้งรหัสใหม่ต่อเลย");
        println!();
        setup_impl(ctx);
    }

    // ---------------- Invoke-VaultSetup ----------------
    pub fn setup(ctx: &Ctx) -> i32 {
        crate::win::init();
        setup_impl(ctx);
        0
    }

    fn set_user_env(name: &str, val: &str) {
        // [Environment]::SetEnvironmentVariable(..., 'User') — กระจาย WM_SETTINGCHANGE ให้ terminal ใหม่เห็นค่า
        run_ps(&format!("[Environment]::SetEnvironmentVariable('{}', '{}', 'User')", name, val.replace('\'', "''")), true);
    }

    fn setup_impl(ctx: &Ctx) {
        let ic = &ctx.ic;
        if in_claude() {
            println!("รันจาก terminal ปกติ — ห้ามรันจากใน Claude Code (มันเปิดไฟล์ที่ต้องย้ายอยู่)");
            return;
        }
        if !close_ai("lock-setup") {
            return;
        }
        if !install_vc() {
            return;
        }
        let letter = if ctx.vault_configured() {
            println!("เจอวอลต์เดิมในเครื่องแล้ว — ใช้ต่อ (ไม่สร้างใหม่ ข้อมูลในวอลต์ไม่ถูกแตะ)");
            show_pending(ctx, "ข้อมูลที่ยังอยู่นอกวอลต์ จะย้ายเข้าไปให้:");
            crate::vault::win::IN_SETUP.store(true, std::sync::atomic::Ordering::Relaxed);
            let rc = crate::vault::unlock(ctx);
            crate::vault::win::IN_SETUP.store(false, std::sync::atomic::Ordering::Relaxed);
            if rc != 0 {
                return;
            }
            let Some(l) = ctx.vault_letter() else { return };
            l
        } else {
            let mut need = 0u64;
            for (k, _) in LINKS {
                let p = ctx.home.join(k);
                if present(&p) && !is_junction(&p) {
                    need += dir_size(&p);
                }
            }
            for e in ext_dirs(ctx) {
                need += dir_size(Path::new(&e.path));
            }
            let lad = p2s(&ctx.lad);
            let free = free_bytes(&format!("{}:\\", lad.chars().next().unwrap_or('C')));
            println!("{} ตั้งค่าล็อก session ด้วยรหัสผ่าน", ic.lock.trim());
            println!("จะเก็บ session และการล็อกอินของ Claude/Codex/Kimi/Gemini ไว้ในที่เก็บเข้ารหัส (VeraCrypt AES)");
            println!("ไม่ต้องย้ายอะไรเอง — session เดิมทั้งหมดจะถูกย้ายเข้าไปให้อัตโนมัติ ใช้ต่อได้เหมือนเดิม:");
            show_pending(ctx, "");
            println!("  ที่ว่างในเครื่อง: {}B", fmt_size(free));
            if free < need + GB {
                println!("ที่ว่างไม่พอ (ต้องมากกว่าข้อมูล + 1 GB)");
                return;
            }
            println!();
            println!("⚠ ลืมรหัสผ่าน = ข้อมูล session ทั้งหมดหายถาวร กู้ไม่ได้ (ไม่มีใครช่วยได้)");
            let yn = read_host("เริ่มเลยไหม? พิมพ์ y แล้วกด Enter (กด Enter เฉยๆ = ยกเลิก)");
            if !yes(&yn) {
                println!("ยกเลิก");
                return;
            }
            let pw = loop {
                let pw = read_pw("ตั้งรหัสผ่าน (อย่างน้อย 8 ตัว ห้ามมี \")");
                if pw.encode_utf16().count() < 8 || pw.contains('"') {
                    println!("สั้นไปหรือมี \" — ลองใหม่");
                    continue;
                }
                let pw2 = read_pw("พิมพ์ซ้ำอีกครั้ง");
                if pw == pw2 {
                    break pw;
                }
                println!("ไม่ตรงกัน ลองใหม่");
            };
            let vf = ctx.vault_file();
            if let Some(d) = vf.parent() {
                let _ = fs::create_dir_all(d);
            }
            // dynamic + quick = sparse file โตตามข้อมูลจริง ขนาดที่ตั้งเป็นแค่เพดาน
            let cap = std::cmp::max(100, need.div_ceil(GB) * 3);
            println!("สร้างวอลต์ (เพดาน {}G) ...", cap);
            flush();
            let Some(vc) = vc_exe() else { return };
            let fmt = vc.with_file_name("VeraCrypt Format.exe");
            let _ = Command::new(&fmt)
                .arg("/create")
                .arg(&vf)
                .args(["/size", &format!("{}G", cap), "/password", &pw, "/encryption", "AES", "/hash", "sha512", "/filesystem", "NTFS", "/dynamic", "/quick", "/silent", "/force"])
                .stdout(Stdio::null())
                .status();
            if !vf.exists() {
                println!("สร้างคอนเทนเนอร์ไม่สำเร็จ ข้อมูลเดิมไม่ถูกแตะ");
                return;
            }
            let Some(l) = free_letter() else {
                println!("mount ไม่สำเร็จ ข้อมูลเดิมไม่ถูกแตะ");
                return;
            };
            if !vc_mount(&vc, &vf, l, &pw) {
                println!("mount ไม่สำเร็จ ข้อมูลเดิมไม่ถูกแตะ");
                return;
            }
            l
        };
        crate::vault::win::sync_links_adopt(ctx, letter, true, true);
        move_ext_dirs(ctx, letter);
        // Claude อ่าน .claude.json จาก CLAUDE_CONFIG_DIR — ชี้ไปใน ~\.claude (ซึ่งอยู่ในวอลต์)
        // ถ้าเดิมตั้งไว้ที่อื่น (ย้ายเข้าวอลต์แล้วเป็น junction) ใช้ค่าเดิมต่อ ห้ามทับ
        let cfg = ctx.home.join(".claude");
        let cfg_s = p2s(&cfg);
        match env_value("CLAUDE_CONFIG_DIR") {
            Some(cur) if !same_path(&cur, &cfg_s) && present(Path::new(&cur)) => println!("  ใช้ CLAUDE_CONFIG_DIR เดิมต่อ ({})", cur),
            _ => {
                set_user_env("CLAUDE_CONFIG_DIR", &cfg_s);
                std::env::set_var("CLAUDE_CONFIG_DIR", &cfg_s);
            }
        }
        // cache ชื่อ session ต้องอยู่ในวอลต์ด้วย (ข้ามไดรฟ์ — rename ไม่ได้ ใช้ copy แล้วลบ)
        let old_cache = ctx.lad.join("ccrm-labels2.tsv");
        if old_cache.exists() {
            let d = cfg.join(".ccrm");
            let _ = fs::create_dir_all(&d);
            let to = d.join("labels2.tsv");
            if fs::rename(&old_cache, &to).is_err() && fs::copy(&old_cache, &to).is_ok() {
                let _ = fs::remove_file(&old_cache);
            }
        }
        install_wrappers(ctx);
        crate::auto::set_sleep_task(true, true, false);
        println!();
        println!("เสร็จแล้ว {} ตอนนี้ปลดล็อกอยู่ (เปิด terminal ใหม่ก่อนใช้ claude ให้ค่า CLAUDE_CONFIG_DIR มีผล)", ic.unlock.trim());
        println!("  ล็อก: claude-lock (หรือ ccrm lock, Ctrl-L ใน ccrm) · ปลดล็อก: claude-unlock หรือแค่เปิด ccrm");
        println!("  โฟลเดอร์โปรเจกต์ไม่ได้ย้ายอัตโนมัติ — สั่ง ccrm lock-projects เพื่อติ๊กเลือกย้ายเข้าวอลต์ทีเดียวหลายอัน");
        if plain_backup(ctx).exists() {
            println!("  ⚠ ข้อมูลเดิมแบบไม่เข้ารหัสยังอยู่ที่ ~\\.ccrm-plain-backup — ลองใช้งานให้แน่ใจแล้วสั่ง ccrm lock-cleanup");
        }
    }
}
