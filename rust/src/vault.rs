// phase 2: ล็อก / ปลดล็อก / lock-status — พอร์ตจากสคริปต์เดิมตรงตัว (ข้อความ ลำดับขั้น exit code เหมือนกัน)
//   mac: _vault_lock / _vault_unlock / _vault_seal / _vault_links / _offer_close_holders / _clear_history / _proj_flag / _vault_status
//   Windows: Invoke-VaultLock / Invoke-VaultUnlock / Sync-VaultLinks / Show-VaultStatus / Clear-TypedHistory / Set-ProjLinksHidden
//            Protect-VaultDirs + Repair-CodexPrivateDirs (ACL) รันเป็น PowerShell ฝังในตัว — ACL ของ .NET พอร์ตตรงๆ เสี่ยงเกิน
// งาน setup/reset/cleanup/auto/lid-watch/ย้ายโปรเจกต์ ยังอยู่ที่สคริปต์เดิม

#[cfg(not(windows))]
pub use mac::{clear_history, heal_lid_plist, lock, status, unlock};
#[cfg(windows)]
pub use win::{lock, protect_vault_dirs, run_ps, status, unlock};

#[cfg(not(windows))]
pub(crate) mod mac {
    use crate::ctx::{p2s, Ctx};
    use std::fs;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::unix::fs::{symlink, PermissionsExt};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::thread::sleep;
    use std::time::Duration;

    const LINKS: [(&str, &str); 4] = [(".codex", "codex-data"), (".kimi-code", "kimi-data"), (".gemini", "gemini-data"), (".claude.json", "claude.json")];
    // โปรแกรมที่แค่อ่านไฟล์ในวอลต์แวบเดียว (ไม่ใช่ AI) — ล็อกแล้วชนให้ลองซ้ำ ไม่ยอมแพ้ทันที
    const TRANSIENT: [&str; 1] = ["IslandAgent"];

    fn is_mac() -> bool {
        cfg!(target_os = "macos")
    }

    pub(crate) fn img(ctx: &Ctx) -> PathBuf {
        ctx.home.join("Library/Application Support/.ws.sparsebundle")
    }

    pub(crate) fn claude_tmp() -> PathBuf {
        // ไม่อิง HOME เลยเปิดให้ override ตอนเทสต์ (เหมือน CCRM_CLAUDE_TMP ของสคริปต์)
        match std::env::var("CCRM_CLAUDE_TMP") {
            Ok(s) if !s.is_empty() => PathBuf::from(s),
            _ => PathBuf::from(format!("/private/tmp/claude-{}", unsafe { libc::getuid() })),
        }
    }

    pub(crate) fn tilde(ctx: &Ctx, p: &str) -> String {
        let h = ctx.home_s();
        match p.strip_prefix(&h) {
            Some(r) if !h.is_empty() => format!("~{}", r),
            _ => p.to_string(),
        }
    }

    fn flush() {
        let _ = std::io::stdout().flush();
    }

    /// อ่านบรรทัดจาก /dev/tty (ไม่มี tty = ว่าง → ยกเลิก เหมือน read < /dev/tty ที่ล้ม)
    pub(crate) fn tty_line() -> String {
        flush();
        let Ok(f) = fs::File::open("/dev/tty") else { return String::new() };
        let mut s = String::new();
        let _ = BufReader::new(f).read_line(&mut s);
        s.trim_end_matches(['\n', '\r']).to_string()
    }

    pub(crate) fn yes(s: &str) -> bool {
        s.starts_with(['y', 'Y'])
    }

    /// _read_pw: prompt ลง /dev/tty, ปิด echo, อ่าน, ขึ้นบรรทัดใหม่
    pub(crate) fn read_pw(prompt: &str) -> String {
        let Ok(mut tty) = fs::OpenOptions::new().read(true).write(true).open("/dev/tty") else { return String::new() };
        let _ = tty.write_all(prompt.as_bytes());
        let _ = tty.flush();
        use std::os::unix::io::AsRawFd;
        let fd = tty.as_raw_fd();
        let mut old: libc::termios = unsafe { std::mem::zeroed() };
        let have = unsafe { libc::tcgetattr(fd, &mut old) } == 0;
        if have {
            let mut t = old;
            t.c_lflag &= !libc::ECHO;
            unsafe { libc::tcsetattr(fd, libc::TCSANOW, &t) };
        }
        let mut buf = Vec::new();
        let mut b = [0u8; 1];
        while let Ok(1) = tty.read(&mut b) {
            if b[0] == b'\n' || b[0] == b'\r' {
                break;
            }
            buf.push(b[0]);
        }
        if have {
            unsafe { libc::tcsetattr(fd, libc::TCSANOW, &old) };
        }
        let _ = tty.write_all(b"\n");
        String::from_utf8_lossy(&buf).into_owned()
    }

    pub(crate) fn mounted(ctx: &Ctx) -> bool {
        ctx.vault_mounted()
    }

    pub(crate) fn notify(msg: &str, auto: bool) {
        println!("{}", msg);
        if auto {
            let _ = Command::new("osascript")
                .arg("-e")
                .arg(format!("display notification \"{}\" with title \"ccrm\"", msg))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }

    pub(crate) fn out(cmd: &str, args: &[&str]) -> String {
        Command::new(cmd).args(args).stderr(Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
    }

    pub(crate) fn detach(mp: &Path) -> bool {
        Command::new("hdiutil").arg("detach").arg(mp).arg("-quiet").stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
    }

    /// process ที่ถือไฟล์ในวอลต์อยู่ (lsof -t +f) ไม่นับตัวเอง
    pub(crate) fn busy(mp: &Path) -> Vec<i32> {
        let me = std::process::id() as i32;
        let mut v: Vec<i32> = out("lsof", &["-t", "+f", "--", &p2s(mp)]).lines().filter_map(|l| l.trim().parse().ok()).filter(|p| *p != me).collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    pub(crate) fn comm(p: i32) -> String {
        let c = out("ps", &["-o", "comm=", "-p", &p.to_string()]);
        let c = c.trim_end_matches('\n');
        c.rsplit('/').next().unwrap_or("").to_string()
    }

    pub(crate) fn is_ai(p: i32) -> bool {
        let c = comm(p);
        if matches!(c.as_str(), "claude" | "codex" | "kimi" | "gemini") {
            return true;
        }
        let a = out("ps", &["-o", "args=", "-p", &p.to_string()]);
        let re = regex::Regex::new(r"(^|/)(codex|gemini|kimi)( |$)").unwrap();
        re.is_match(a.trim_end_matches('\n'))
    }

    /// _proc_list: บรรทัด "pid comm" จาก ps ตรงตัว
    pub(crate) fn proc_lines(ps: &[i32]) -> Vec<String> {
        ps.iter().flat_map(|p| out("ps", &["-o", "pid=,comm=", "-p", &p.to_string()]).lines().map(str::to_string).collect::<Vec<_>>()).collect()
    }

    /// ชื่อโปรแกรม (awk '{print $2}' | xargs basename)
    pub(crate) fn proc_names(ps: &[i32]) -> Vec<String> {
        proc_lines(ps).iter().filter_map(|l| l.split_whitespace().nth(1).map(|s| s.rsplit('/').next().unwrap_or(s).to_string())).collect()
    }

    pub(crate) fn alive(p: i32) -> bool {
        unsafe { libc::kill(p, 0) == 0 }
    }

    pub(crate) fn term_wait(ps: &[i32]) -> Vec<i32> {
        for p in ps {
            unsafe { libc::kill(*p, libc::SIGTERM) };
        }
        let mut left: Vec<i32> = vec![];
        for _ in 0..6 {
            left = ps.iter().copied().filter(|p| alive(*p)).collect();
            if left.is_empty() {
                break;
            }
            sleep(Duration::from_millis(500));
        }
        left
    }

    // ---------------- ลิงก์ของค่ายอื่น (ไม่ adopt — แค่ซ่อม symlink) ----------------
    pub(crate) fn vault_links(ctx: &Ctx) {
        vault_links_adopt(ctx, false)
    }

    /// _vault_links [adopt] — adopt = ย้ายของที่ยังอยู่ข้างนอกเข้าวอลต์ด้วย (ตอน setup)
    pub(crate) fn vault_links_adopt(ctx: &Ctx, adopt: bool) {
        let mp = ctx.vault_mp();
        for (name, inner) in LINKS {
            let src = ctx.home.join(name);
            let dst = mp.join(inner);
            let md = fs::symlink_metadata(&src);
            if let Ok(m) = &md {
                if m.file_type().is_symlink() {
                    let t = fs::read_link(&src).map(|t| p2s(&t)).unwrap_or_default();
                    if t != p2s(&dst) {
                        println!("  ! ~/{} เป็น symlink ไปที่อื่น ({}) ข้ามไป", name, t);
                    }
                    continue;
                }
                // มีของจริงอยู่ข้างนอก
                if dst.exists() {
                    if src.is_file() && dst.is_file() {
                        // CLI เขียนไฟล์ใหม่ทับ symlink — ตัวข้างนอกใหม่กว่า เก็บเข้าวอลต์
                        if Command::new("cp").arg("-p").arg(&src).arg(&dst).status().map(|s| s.success()).unwrap_or(false) {
                            let _ = fs::remove_file(&src);
                        }
                    } else {
                        println!("  ! มีทั้ง ~/{} และในวอลต์ ไม่แตะ — รวมเองแล้วรัน ccrm lock-setup ใหม่", name);
                        continue;
                    }
                } else if adopt {
                    if !crate::setup::adopt(ctx, &src, &dst, false) {
                        continue;
                    }
                } else {
                    continue;
                }
            }
            if dst.exists() {
                let _ = symlink(&dst, &src);
            }
        }
    }

    // ---------------- ประวัติคำสั่ง ----------------
    pub fn clear_history(ctx: &Ctx) {
        for f in [".zsh_history", ".bash_history", ".python_history", ".node_repl_history", ".mysql_history", ".mariadb_history", ".psql_history", ".sqlite_history", ".lesshst"] {
            let p = ctx.home.join(f);
            if p.is_file() {
                let _ = fs::OpenOptions::new().write(true).truncate(true).open(&p);
            }
        }
        if let Ok(rd) = fs::read_dir(ctx.home.join(".zsh_sessions")) {
            for e in rd.flatten() {
                if !e.file_name().to_string_lossy().starts_with('.') {
                    let _ = fs::remove_file(e.path());
                }
            }
        }
        let zshenv = ctx.home.join(".zshenv");
        let has = fs::read_to_string(&zshenv).map(|s| s.contains("SHELL_SESSION_HISTORY=0")).unwrap_or(false);
        if !has {
            if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&zshenv) {
                let _ = f.write_all("\n# ccrm: ไม่ให้ Terminal.app เก็บประวัติคำสั่งแยกต่อหน้าต่าง (~/.zsh_sessions)\nexport SHELL_SESSION_HISTORY=0\n".as_bytes());
            }
        }
    }

    // ---------------- ลิงก์โปรเจกต์ (Ctrl-E) ซ่อนตอนล็อก ----------------
    fn proj_links(ctx: &Ctx) -> Vec<String> {
        fs::read_to_string(ctx.vault_mp().join(".ccrm/projects.tsv"))
            .map(|s| s.lines().map(|l| l.split('\t').next().unwrap_or("").to_string()).collect())
            .unwrap_or_default()
    }

    fn proj_flag(flag: &str, ls: &[String]) {
        for l in ls {
            if l.is_empty() {
                continue;
            }
            if fs::symlink_metadata(l).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
                let _ = Command::new("chflags").args(["-h", flag]).arg(l).stdout(Stdio::null()).stderr(Stdio::null()).status();
            }
        }
    }

    pub(crate) fn entries(d: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(d).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        v.sort();
        v
    }

    pub(crate) fn chmod(p: &Path, m: u32) {
        let _ = fs::set_permissions(p, fs::Permissions::from_mode(m));
    }

    pub(crate) fn seal(ctx: &Ctx) {
        let mp = ctx.vault_mp();
        if !mounted(ctx) && mp.is_dir() {
            let e = entries(&mp);
            if e.is_empty() {
                chmod(&mp, 0o000);
            } else {
                let five: String = e.iter().take(5).map(|s| format!("{} ", s)).collect();
                println!("  ! มีไฟล์ใน ~/.claude ตอนล็อก (มีโปรแกรมเขียนเข้ามา): {}", five);
            }
        }
        let _ = fs::remove_file(ctx.home.join(".claude.json.backup"));
        let _ = fs::remove_dir_all(claude_tmp());
    }

    // ---------------- ปลดล็อก ----------------
    pub(crate) fn attach(ctx: &Ctx) -> bool {
        attach_at(ctx, &ctx.vault_mp(), String::new())
    }

    /// _vault_attach mp [pw] — มีรหัสมาให้ = ลองรหัสนั้นก่อน ผิดค่อยถามใหม่
    pub(crate) fn attach_at(ctx: &Ctx, mp: &Path, pw0: String) -> bool {
        let mut pw = pw0;
        for i in 1..=3 {
            if pw.is_empty() {
                pw = read_pw("🔒 รหัสผ่านวอลต์: ");
            }
            if pw.is_empty() {
                return false;
            }
            // -stdinpass: รหัสไม่ผ่าน argv และไม่ลง Keychain
            let ok = Command::new("hdiutil")
                .arg("attach")
                .arg(img(ctx))
                .args(["-stdinpass", "-mountpoint"])
                .arg(mp)
                .args(["-nobrowse", "-quiet"])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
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
            if ok {
                return true;
            }
            println!("รหัสไม่ถูก ลองใหม่ ({}/3)", i);
            pw.clear();
        }
        false
    }

    pub fn unlock(ctx: &Ctx) -> i32 {
        if !is_mac() {
            println!("ล็อก/ปลดล็อกยังรองรับแค่ macOS");
            return 1;
        }
        if !ctx.vault_configured() {
            println!("ยังไม่ได้ตั้งค่าล็อก — พิมพ์ ccrm lock-setup");
            return 1;
        }
        let mp = ctx.vault_mp();
        if mounted(ctx) {
            vault_links(ctx);
            proj_flag("nohidden", &proj_links(ctx));
            println!("🔓 ปลดล็อกอยู่แล้ว");
            return 0;
        }
        let _ = fs::create_dir_all(&mp);
        chmod(&mp, 0o700);
        if !entries(&mp).is_empty() {
            // มีอะไรเขียนลง mountpoint ตอนล็อก — mount ทับจะซ่อนมันไว้ เสนอย้ายออกไปไว้ข้างๆ (ไม่ลบ) แล้วปลดล็อกต่อ
            let name = format!(".ccrm-stray-{}", chrono::Local::now().format("%Y%m%d-%H%M%S"));
            let stray = ctx.home.join(&name);
            println!("⚠ มีไฟล์ถูกเขียนลง ~/.claude ตอนล็อกอยู่ (ถ้าปลดล็อกทับ ไฟล์พวกนี้จะถูกซ่อน):");
            let ls = out("ls", &["-lA", &p2s(&mp)]);
            for l in ls.lines().skip(1).take(15) {
                println!("{}", l);
            }
            print!("ย้ายไปไว้ที่ ~/{} แล้วปลดล็อกต่อไหม? พิมพ์ y แล้วกด Enter (กด Enter เฉยๆ = ไม่ปลดล็อก): ", name);
            if !yes(&tty_line()) {
                chmod(&mp, 0o000);
                println!("ยังไม่ปลดล็อก");
                return 1;
            }
            if fs::create_dir(&stray).is_err() {
                return 1;
            }
            chmod(&stray, 0o700);
            for e in entries(&mp) {
                let from = mp.join(&e);
                if fs::rename(&from, stray.join(&e)).is_err() {
                    let _ = Command::new("mv").arg(&from).arg(format!("{}/", p2s(&stray))).status();
                }
            }
            if !entries(&mp).is_empty() {
                chmod(&mp, 0o000);
                println!("ย้ายไม่หมด — ยังไม่ปลดล็อก");
                return 1;
            }
            println!("  ✓ ย้ายไว้ที่ ~/{} แล้ว (ดูว่าเป็นของอะไร แล้วลบทิ้งได้)", name);
        }
        if !attach(ctx) {
            chmod(&mp, 0o000);
            println!("ปลดล็อกไม่สำเร็จ");
            return 1;
        }
        vault_links(ctx);
        proj_flag("nohidden", &proj_links(ctx));
        println!("🔓 ปลดล็อกแล้ว");
        0
    }

    // ---------------- ล็อก ----------------
    /// terminal/shell/Finder ไม่ปิดให้ (ปิดแล้วหน้าต่างหาย) บอกให้ cd ออกเอง — คืน true = ปิดครบและไม่มีตัวที่ต้อง cd ออก
    fn offer_close_holders(ctx: &Ctx, ps: &[i32]) -> bool {
        let mp = p2s(&ctx.vault_mp());
        let mut kill_list = vec![];
        let mut keep = vec![];
        println!("ยังล็อกไม่ได้ — มีโปรแกรมเปิดไฟล์ในวอลต์อยู่:");
        for &p in ps {
            let c = comm(p);
            if c.is_empty() {
                continue;
            }
            let f = out("lsof", &["-p", &p.to_string(), "-Fn"])
                .lines()
                .find(|l| l.starts_with(&format!("n{}", mp)))
                .map(|l| l[1..].to_string())
                .unwrap_or_default();
            let f = tilde(ctx, &f);
            match c.as_str() {
                "zsh" | "-zsh" | "bash" | "-bash" | "sh" | "fish" | "login" | "tmux" | "screen" | "Terminal" | "iTerm2" | "Finder" => {
                    keep.push(p);
                    println!("  {:>6} {:<14} {}  ← terminal/หน้าต่าง: cd ออกหรือปิดเอง", p, c, f);
                }
                _ => {
                    kill_list.push(p);
                    println!("  {:>6} {:<14} {}", p, c, f);
                }
            }
        }
        if kill_list.is_empty() {
            return false;
        }
        print!("ให้ปิดโปรแกรมพวกนี้แล้วล็อกเลยไหม? (ssh = ตัดการเชื่อมต่อนั้น) พิมพ์ y แล้วกด Enter (กด Enter เฉยๆ = ไม่ล็อก): ");
        if !yes(&tty_line()) {
            println!("ยกเลิก — ยังไม่ล็อก");
            return false;
        }
        let left = term_wait(&kill_list);
        if !left.is_empty() {
            let s: String = left.iter().map(|p| format!(" {}", p)).collect();
            println!("  ! ปิดไม่ลง:{}", s);
        }
        keep.is_empty()
    }

    /// auto = มาจาก sleep hook / ตัวเฝ้าพับจอ — ปิด AI CLI ให้เอง ไม่ถามอะไร ไม่ฆ่าอย่างอื่น ไม่ใช้ -force (กันอิมเมจพัง)
    pub fn lock(ctx: &Ctx, auto: bool) -> i32 {
        clear_history(ctx);
        if !is_mac() {
            println!("ล็อก/ปลดล็อกยังรองรับแค่ macOS");
            return 1;
        }
        if !ctx.vault_configured() {
            println!("ยังไม่ได้ตั้งค่าล็อก — พิมพ์ ccrm lock-setup");
            return 1;
        }
        let _ = std::env::set_current_dir("/");
        let mp = ctx.vault_mp();
        if !mounted(ctx) {
            seal(ctx);
            println!("🔒 ล็อกอยู่แล้ว");
            return 0;
        }
        vault_links(ctx);
        let b = busy(&mp);
        if !b.is_empty() {
            let ai: Vec<i32> = b.iter().copied().filter(|p| is_ai(*p)).collect();
            if !ai.is_empty() {
                if !auto {
                    println!("AI CLI ยังเปิดอยู่:");
                    for l in proc_lines(&ai) {
                        println!("{}", l);
                    }
                    print!("ให้ปิดโปรแกรมพวกนี้แล้วล็อกเลยไหม? พิมพ์ y แล้วกด Enter (กด Enter เฉยๆ = ไม่ล็อก): ");
                    if !yes(&tty_line()) {
                        println!("ยกเลิก — ยังไม่ล็อก");
                        return 1;
                    }
                }
                term_wait(&ai);
            }
        }
        let plinks = proj_links(ctx);
        if !detach(&mp) {
            sleep(Duration::from_secs(1));
            if !detach(&mp) {
                // ตัวอ่านชั่วคราว (เช่น IslandAgent อ่านไฟล์แชทแวบเดียวทุกวินาที) — ขวางแค่จังหวะเดียว ลองซ้ำก่อนยอมแพ้
                for _ in 0..10 {
                    let b = busy(&mp);
                    if b.is_empty() {
                        if detach(&mp) {
                            break;
                        }
                        // สคริปต์: ไม่มีใครถือแต่ถอดไม่ออก → วนต่อ (ไม่ break)
                    } else {
                        let n = proc_names(&b).iter().filter(|n| !TRANSIENT.contains(&n.as_str())).count();
                        if n != 0 {
                            break;
                        }
                    }
                    sleep(Duration::from_millis(500));
                    if detach(&mp) {
                        break;
                    }
                }
            }
            // สั่งล็อกเอง — โชว์ว่าใครถือไฟล์อะไร แล้วถามปิดให้ (sleep/พับจอ/ล็อกหน้าจอ ไม่ปิดโปรแกรมที่ไม่ใช่ AI ให้เอง)
            if mounted(ctx) && !auto {
                let b = busy(&mp);
                if !b.is_empty() && offer_close_holders(ctx, &b) {
                    // เพิ่งปิด — macOS ยังปล่อยไฟล์ไม่ทัน ลองถอดซ้ำสักพัก
                    for _ in 0..10 {
                        if detach(&mp) {
                            break;
                        }
                        sleep(Duration::from_millis(500));
                    }
                }
            }
            if mounted(ctx) {
                let b = busy(&mp);
                if b.is_empty() {
                    // ไม่เห็นใครถือ = ของระบบ (Spotlight/fseventsd เป็นของ root มองไม่เห็น) หรือเพิ่งปล่อยไม่ทัน
                    notify("ยังล็อกไม่ได้ — macOS ยังใช้วอลต์อยู่ (เช่น Spotlight) ลองสั่งล็อกอีกครั้งในไม่กี่วินาที", auto);
                    return 1;
                }
                let mut names = proc_names(&b);
                names.sort();
                names.dedup();
                let s: String = names.iter().map(|n| format!("{} ", n)).collect();
                notify(&format!("ยังล็อกไม่ได้ — มีโปรแกรมเปิดไฟล์ในวอลต์อยู่: {}", s), auto);
                if !auto {
                    println!("(terminal ที่ cd อยู่ใน ~/.claude ก็นับ — cd ออกหรือปิดก่อน)");
                }
                return 1;
            }
        }
        seal(ctx);
        proj_flag("hidden", &plinks);
        println!("🔒 ล็อกแล้ว");
        0
    }

    // ---------------- ตัวเฝ้าพับจอ (beta) ----------------
    /// plist ที่ lock-auto รุ่นก่อนเขียนไว้สั่ง /bin/bash ~/.local/bin/ccrm lid-watch — พอ ccrm เป็นตัว Rust
    /// bash รันไบนารีไม่ได้ ตัวเฝ้าพับจอเลยตายเงียบ ซ่อมให้: ตัดบรรทัด /bin/bash ออกแล้วโหลดใหม่ (ไบนารีส่ง lid-watch ให้สคริปต์เดิม)
    pub fn heal_lid_plist(ctx: &Ctx) {
        let pl = ctx.home.join("Library/LaunchAgents/com.cznpsk.ccrm-lidlock.plist");
        let Ok(s) = fs::read_to_string(&pl) else { return };
        let bash = "    <string>/bin/bash</string>\n";
        if !s.contains(bash) {
            return;
        }
        let me = ctx.home.join(".local/bin/ccrm");
        let mut head = [0u8; 2];
        let is_script = fs::File::open(&me).and_then(|mut f| f.read_exact(&mut head)).map(|_| &head == b"#!").unwrap_or(true);
        if is_script {
            return;
        }
        if fs::write(&pl, s.replacen(bash, "", 1)).is_err() {
            return;
        }
        if std::env::var_os("CCRM_TEST_NO_LAUNCHCTL").is_some() {
            return;
        }
        let dom = format!("gui/{}", unsafe { libc::getuid() });
        for a in ["bootout", "bootstrap"] {
            let _ = Command::new("launchctl").arg(a).arg(&dom).arg(&pl).stdout(Stdio::null()).stderr(Stdio::null()).status();
        }
    }

    // ---------------- lock-status ----------------
    pub fn status(ctx: &Ctx) -> i32 {
        if !is_mac() {
            println!("ล็อกยังรองรับแค่ macOS");
            return 0;
        }
        if !ctx.vault_configured() {
            println!("ยังไม่ได้ตั้งค่าล็อก — พิมพ์ ccrm lock-setup");
            return 0;
        }
        let m = mounted(ctx);
        println!("{}", if m { "🔓 ปลดล็อกอยู่" } else { "🔒 ล็อกอยู่" });
        let la = ctx.home.join("Library/LaunchAgents");
        if la.join("com.cznpsk.ccrm-sleeplock.plist").is_file() {
            println!("ล็อกอัตโนมัติตอน sleep: เปิด");
        } else {
            println!("ล็อกอัตโนมัติตอน sleep: ปิด (ccrm lock-auto on)");
        }
        if la.join("com.cznpsk.ccrm-lidlock.plist").is_file() {
            println!("ล็อกอัตโนมัติตอนพับจอ/ล็อกหน้าจอ: เปิด");
        } else {
            println!("ล็อกอัตโนมัติตอนพับจอ/ล็อกหน้าจอ: ปิด (ccrm lock-auto on)");
        }
        let pt = ctx.vault_mp().join(".ccrm/projects.tsv");
        if m && fs::metadata(&pt).map(|x| x.len() > 0).unwrap_or(false) {
            println!("📁 โปรเจกต์ที่อยู่ในวอลต์:");
            for l in fs::read_to_string(&pt).unwrap_or_default().lines() {
                let mut it = l.splitn(2, '\t');
                let a = it.next().unwrap_or("");
                let b = it.next().unwrap_or("");
                println!("   {}  →  {}", tilde(ctx, a), tilde(ctx, b));
            }
        }
        if ctx.home.join(".ccrm-plain-backup").is_dir() {
            println!("⚠ มีข้อมูลเดิมแบบไม่เข้ารหัสค้างที่ ~/.ccrm-plain-backup — ใช้งานได้ปกติแล้วสั่ง ccrm lock-cleanup");
        }
        0
    }
}

#[cfg(windows)]
pub(crate) mod win {
    use crate::ctx::{p2s, starts_with_ci, strip_verbatim, Ctx};
    use std::fs;
    use std::io::{BufRead, Write};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::thread::sleep;
    use std::time::Duration;

    const LINKS: [(&str, &str); 4] = [(".claude", "claude"), (".codex", "codex-data"), (".kimi-code", "kimi-data"), (".gemini", "gemini-data")];

    fn flush() {
        let _ = std::io::stdout().flush();
    }

    pub(crate) fn vc_exe() -> Option<PathBuf> {
        for v in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(d) = std::env::var_os(v) {
                let p = Path::new(&d).join("VeraCrypt").join("VeraCrypt.exe");
                if p.exists() {
                    return Some(p);
                }
            }
        }
        None
    }

    pub(crate) fn drive_exists(l: char) -> bool {
        Path::new(&format!("{}:\\", l)).exists()
    }

    pub(crate) fn free_letter() -> Option<char> {
        let used = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
        ['V', 'W', 'Y', 'Z', 'U', 'T', 'S', 'R', 'Q', 'P'].into_iter().find(|l| used & (1 << (*l as u32 - 'A' as u32)) == 0)
    }

    /// Read-Host: "<prompt>: " แล้วอ่านบรรทัด
    pub(crate) fn read_host(prompt: &str) -> String {
        print!("{}: ", prompt);
        flush();
        let mut s = String::new();
        let _ = std::io::stdin().lock().read_line(&mut s);
        s.trim_end_matches(['\n', '\r']).to_string()
    }

    pub(crate) fn yes(s: &str) -> bool {
        s.starts_with(['y', 'Y'])
    }

    /// Read-Pw: ปิด echo ของ console ระหว่างพิมพ์
    pub(crate) fn read_pw(prompt: &str) -> String {
        use windows_sys::Win32::System::Console::{GetConsoleMode, GetStdHandle, SetConsoleMode, STD_INPUT_HANDLE};
        print!("{}: ", prompt);
        flush();
        let h = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
        let mut m = 0u32;
        let have = unsafe { GetConsoleMode(h, &mut m) } != 0;
        if have {
            unsafe { SetConsoleMode(h, m & !0x4) };
        }
        let mut s = String::new();
        let _ = std::io::stdin().lock().read_line(&mut s);
        if have {
            unsafe { SetConsoleMode(h, m) };
        }
        println!();
        s.trim_end_matches(['\n', '\r']).to_string()
    }

    pub(crate) fn vc_mount(vc: &Path, file: &Path, l: char, pw: &str) -> bool {
        let _ = Command::new(vc)
            .arg("/volume")
            .arg(file)
            .args(["/letter", &l.to_string(), "/password", pw, "/quit", "/silent", "/history", "n", "/nowaitdlg", "y"])
            .stdout(Stdio::null())
            .status();
        // VeraCrypt คืนก่อน mount เสร็จบางที — รอไดรฟ์โผล่
        for _ in 0..20 {
            if drive_exists(l) {
                return true;
            }
            sleep(Duration::from_millis(300));
        }
        false
    }

    pub(crate) fn vc_dismount(l: char) -> bool {
        let Some(vc) = vc_exe() else { return false };
        let _ = Command::new(vc).args(["/dismount", &l.to_string(), "/quit", "/silent"]).stdout(Stdio::null()).status();
        for _ in 0..10 {
            if !drive_exists(l) {
                return true;
            }
            sleep(Duration::from_millis(300));
        }
        false
    }

    pub(crate) fn is_junction(p: &Path) -> bool {
        fs::symlink_metadata(p).map(|m| m.file_type().is_symlink()).unwrap_or(false)
    }

    pub(crate) fn link_target(p: &Path) -> String {
        fs::read_link(p).map(|t| strip_verbatim(&p2s(&t))).unwrap_or_default()
    }

    /// Set-Junction: ไม่ใช่ junction = false · ชี้ถูกแล้ว = true · ชี้ที่อื่น = ลบตัวลิงก์แล้วสร้างใหม่
    pub(crate) fn set_junction(p: &Path, target: &str) -> bool {
        if fs::symlink_metadata(p).is_ok() {
            if !is_junction(p) {
                return false;
            }
            if link_target(p).eq_ignore_ascii_case(target) {
                return true;
            }
            // remove_dir บน junction ลบแค่ตัวลิงก์ ไม่แตะไส้ในปลายทาง
            let _ = fs::remove_dir(p);
        }
        let _ = Command::new("cmd").arg("/c").arg("mklink").arg("/J").arg(p).arg(target).stdout(Stdio::null()).stderr(Stdio::null()).status();
        true
    }

    pub(crate) fn read_lines(p: &Path) -> Vec<String> {
        fs::read_to_string(p).map(|s| s.trim_start_matches('\u{feff}').lines().map(|l| l.trim_end_matches('\r').to_string()).collect()).unwrap_or_default()
    }

    // ---------------- ACL (PowerShell ฝังในตัว — เหมือน Protect-VaultDirs ทุกบรรทัด) ----------------
    const PROTECT_PS: &str = r#"
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
$vaultNames = @('claude', 'codex-data', 'kimi-data', 'gemini-data')
function Get-AiProcs {
  $names = 'claude', 'codex', 'kimi', 'gemini'
  $ps = @(Get-Process -Name $names -ErrorAction SilentlyContinue)
  $ps += @(Get-CimInstance Win32_Process -Filter "Name='node.exe'" -ErrorAction SilentlyContinue |
    Where-Object { $_.CommandLine -match '[\\/](codex|gemini|kimi|claude-code)[\\/ ]' } |
    ForEach-Object { Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue })
  return @($ps | Where-Object { $_ -and $_.Id -ne $PID })
}
function Set-PrivateAcl([string]$dir, [bool]$repair) {
  $me = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
  $ok = @($me, 'S-1-5-18', 'S-1-5-32-544')
  if (-not $repair) {
    try {
      $bad = @((Get-Acl -LiteralPath $dir).Access | Where-Object {
          try { $ok -notcontains $_.IdentityReference.Translate([Security.Principal.SecurityIdentifier]).Value } catch { $true }
        })
      if ($bad.Count -eq 0) { return }
    } catch {}
  }
  & icacls $dir /inheritance:r /grant:r "*${me}:(OI)(CI)F" '*S-1-5-18:(OI)(CI)F' '*S-1-5-32-544:(OI)(CI)F' /C /Q | Out-Null
  & icacls (Join-Path $dir '*') /reset /T /C /Q 2>$null | Out-Null
}
function Test-CodexPrivate([string]$d, $me) {
  try {
    $acl = Get-Acl -LiteralPath $d
    $rules = @($acl.Access)
    return ($acl.AreAccessRulesProtected -and $acl.GetOwner([Security.Principal.SecurityIdentifier]) -eq $me -and $rules.Count -eq 1 -and
      $rules[0].IdentityReference.Translate([Security.Principal.SecurityIdentifier]) -eq $me -and
      $rules[0].FileSystemRights -eq 'FullControl' -and $rules[0].AccessControlType -eq 'Allow' -and
      $rules[0].InheritanceFlags -eq 'ContainerInherit, ObjectInherit' -and $rules[0].PropagationFlags -eq 'None')
  } catch { return $false }
}
function Repair-CodexPrivateDirs([string]$codexDir) {
  $me = [Security.Principal.WindowsIdentity]::GetCurrent().User
  $running = @(Get-AiProcs | Where-Object { $_.ProcessName -eq 'codex' -or $_.ProcessName -eq 'node' }).Count -gt 0
  foreach ($d in @(Get-ChildItem -LiteralPath $codexDir -Directory -Force -Filter 'app-server-*' -ErrorAction SilentlyContinue)) {
    if ($d.LinkType -or (Test-CodexPrivate $d.FullName $me)) { continue }
    if (-not $running) {
      try { Remove-Item -LiteralPath $d.FullName -Recurse -Force -ErrorAction Stop; continue } catch {}
    }
    try {
      $sec = New-Object System.Security.AccessControl.DirectorySecurity
      $sec.SetOwner($me)
      $sec.SetAccessRuleProtection($true, $false)
      $sec.AddAccessRule((New-Object System.Security.AccessControl.FileSystemAccessRule($me, 'FullControl', 'ContainerInherit, ObjectInherit', 'None', 'Allow')))
      $d.SetAccessControl($sec)
    } catch { Write-Host "  ! ตั้งสิทธิ์ $($d.FullName) ไม่ได้: $($_.Exception.Message)" }
  }
}
$root = $letter + ':\'
$marker = Join-Path $root '.ccrm-acl2'
$repair = -not (Test-Path -LiteralPath $marker)
if ($repair) { Write-Host 'กำลังตั้งสิทธิ์ไฟล์ในวอลต์ (ครั้งเดียว อาจใช้เวลาสักครู่) ...' }
foreach ($d in @(Get-ChildItem -LiteralPath $root -Directory -Force -ErrorAction SilentlyContinue)) {
  if ($d.Name -in $vaultNames -or $d.Name -like 'ext-*') { Set-PrivateAcl $d.FullName $repair }
  if ($d.Name -eq 'codex-data' -or $d.Name -eq 'ext-codex') { Repair-CodexPrivateDirs $d.FullName }
}
if ($repair) { try { [System.IO.File]::WriteAllText($marker, '1') } catch {} }
"#;

    fn b64(data: &[u8]) -> String {
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
        for c in data.chunks(3) {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            s.push(T[(n >> 18) as usize & 63] as char);
            s.push(T[(n >> 12) as usize & 63] as char);
            s.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
            s.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
        }
        s
    }

    /// รันสคริปต์ PowerShell ฝังในตัวผ่าน -EncodedCommand (ไม่ต้องหนีอักขระ ไม่ต้องเขียนไฟล์) — คืน exit code
    pub fn run_ps(script: &str, quiet: bool) -> i32 {
        // ปิด progress — ไม่งั้นตอน stdout/stderr ไม่ใช่ console (ssh, pipe) PowerShell พ่น #< CLIXML ออกมา
        let script = format!("$ProgressPreference = 'SilentlyContinue'\n{}", script);
        let utf16: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-OutputFormat", "Text", "-EncodedCommand", &b64(&utf16)]);
        // สคริปต์พวกนี้ไม่อ่าน input — ห้ามรับ stdin ต่อจาก ccrm (stdin ที่เป็น pipe ทำ powershell ค้างรอ EOF)
        c.stdin(Stdio::null());
        if quiet {
            c.stdout(Stdio::null()).stderr(Stdio::null());
        }
        c.status().ok().and_then(|s| s.code()).unwrap_or(1)
    }

    pub fn protect_vault_dirs(l: char) {
        run_ps(&format!("$letter = '{}'\n{}", l, PROTECT_PS), false);
    }

    // ---------------- Sync-VaultLinks (ไม่ adopt) ----------------
    pub(crate) fn sync_links(ctx: &Ctx, l: char, protect: bool) {
        sync_links_adopt(ctx, l, protect, false);
    }

    /// lock-setup ปลดล็อกวอลต์เดิมก่อนย้ายข้อมูลเข้า — ระหว่างนั้นไม่ต้องเตือน "สั่ง lock-setup" (กำลังรันอยู่)
    pub(crate) static IN_SETUP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    /// adopt = ตอน lock-setup: โฟลเดอร์จริงนอกวอลต์ย้ายเข้าไป (setup::win::adopt_dir) แทนการเตือน
    pub(crate) fn sync_links_adopt(ctx: &Ctx, l: char, protect: bool, adopt: bool) {
        for (k, inner) in LINKS {
            let src = ctx.home.join(k);
            let dst = format!("{}:\\{}", l, inner);
            if fs::symlink_metadata(&src).is_ok() && !is_junction(&src) && adopt && !crate::setup::adopt_dir(ctx, l, k, &src, &dst) {
                continue;
            }
            if fs::symlink_metadata(&src).is_ok() && !is_junction(&src) {
                // เป็นโฟลเดอร์จริงนอกวอลต์ (ย้ายไม่ครบตอน setup หรือ AI สร้างใหม่ตอนล็อกอยู่) — แชทในนั้นไม่ได้เข้ารหัส
                if !IN_SETUP.load(std::sync::atomic::Ordering::Relaxed) && fs::read_dir(&src).map(|mut r| r.next().is_some()).unwrap_or(false) {
                    println!("  ⚠ ~\\{} ยังอยู่นอกวอลต์ (แชทในนั้นไม่ได้เข้ารหัส ไม่มีไอคอนล็อก) — สั่ง ccrm lock-setup เพื่อย้ายเข้า", k);
                }
                continue;
            }
            if !Path::new(&dst).exists() {
                // .claude ต้องมีเสมอ (เป็นที่เก็บ .claude.json ด้วย) ค่ายอื่นสร้างเมื่อมีของ
                if k != ".claude" {
                    continue;
                }
                let _ = fs::create_dir_all(&dst);
            }
            if !set_junction(&src, &dst) {
                println!("  ! ~\\{} ไม่ใช่ junction ข้ามไป", k);
            }
        }
        // .claude.json ข้างนอก (CLI รุ่นก่อนตั้ง CLAUDE_CONFIG_DIR เขียนไว้) — เก็บเข้าวอลต์
        let cj = ctx.home.join(".claude.json");
        let cj_in = PathBuf::from(format!("{}:\\claude\\.claude.json", l));
        if cj.exists() && (adopt || !cj_in.exists()) && fs::copy(&cj, &cj_in).is_ok() {
            let bk = ctx.home.join(".ccrm-plain-backup");
            let _ = fs::create_dir_all(&bk);
            let _ = fs::rename(&cj, bk.join(format!(".claude.json.{}", chrono::Local::now().format("%Y%m%d-%H%M%S"))));
        }
        // junction ของที่เก็บนอกที่ปกติ — ชี้อักษรไดรฟ์ปัจจุบัน
        for ln in read_lines(Path::new(&format!("{}:\\ext-links.txt", l))) {
            let a: Vec<&str> = ln.split('|').collect();
            if a.len() != 2 {
                continue;
            }
            let dst = format!("{}:\\{}", l, a[1]);
            // ไดรฟ์ภายนอกถอดอยู่ — ข้าม ไม่ต้องฟ้อง error ทุกครั้งที่ปลดล็อก
            if !Path::new(a[0]).parent().map(|p| p.exists()).unwrap_or(false) {
                continue;
            }
            if Path::new(&dst).exists() && !set_junction(Path::new(a[0]), &dst) {
                println!("  ! {} ไม่ใช่ junction ข้ามไป", a[0]);
            }
        }
        if protect {
            protect_vault_dirs(l);
        }
        set_proj_hidden(false, &proj_links(ctx));
    }

    // ---------------- ลิงก์โปรเจกต์ ----------------
    fn proj_links(ctx: &Ctx) -> Vec<String> {
        read_lines(&ctx.home.join(".claude").join(".ccrm").join("projects.tsv")).iter().map(|l| l.split('\t').next().unwrap_or("").to_string()).filter(|s| !s.is_empty()).collect()
    }

    fn set_proj_hidden(hide: bool, paths: &[String]) {
        let f = if hide { "+" } else { "-" };
        for p in paths {
            if is_junction(Path::new(p)) {
                let _ = Command::new("attrib").arg(format!("{}h", f)).arg(format!("{}s", f)).arg("/L").arg(p).stdout(Stdio::null()).stderr(Stdio::null()).status();
            }
        }
    }

    // ---------------- ประวัติ / temp ----------------
    fn clear_history(ctx: &Ctx) {
        let mut files: Vec<PathBuf> = vec![];
        if let Some(ad) = std::env::var_os("APPDATA") {
            let d = Path::new(&ad).join("Microsoft\\Windows\\PowerShell\\PSReadLine");
            if let Ok(rd) = fs::read_dir(&d) {
                for e in rd.flatten() {
                    if e.file_name().to_string_lossy().to_lowercase().ends_with("_history.txt") {
                        files.push(e.path());
                    }
                }
            }
        }
        for n in [".bash_history", ".python_history", ".node_repl_history", ".mysql_history", ".mariadb_history", ".psql_history", ".sqlite_history", ".lesshst"] {
            files.push(ctx.home.join(n));
        }
        for f in files {
            if f.is_file() {
                // เขียนว่างแทนลบ (PSReadLine ถือไฟล์อยู่)
                let _ = fs::OpenOptions::new().write(true).truncate(true).open(&f);
            }
        }
    }

    fn clear_claude_temp(ctx: &Ctx) {
        let _ = fs::remove_file(ctx.home.join(".claude.json.backup"));
        if let Some(t) = std::env::var_os("TEMP") {
            let _ = fs::remove_dir_all(Path::new(&t).join("claude"));
        }
    }

    // ---------------- AI CLI ที่เปิดอยู่ (Get-AiProcs) ----------------
    pub(crate) struct Proc {
        pub(crate) id: u32,
        pub(crate) name: String,
    }

    fn cmdline(pid: u32) -> String {
        use windows_sys::Wdk::System::Threading::NtQueryInformationProcess;
        use windows_sys::Win32::Foundation::{CloseHandle, UNICODE_STRING};
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return String::new();
            }
            let mut buf = vec![0u8; 65536];
            let mut ret = 0u32;
            // ProcessCommandLineInformation = 60 (Windows 8.1+)
            let st = NtQueryInformationProcess(h, 60, buf.as_mut_ptr().cast(), buf.len() as u32, &mut ret);
            CloseHandle(h);
            if st < 0 {
                return String::new();
            }
            let us = &*(buf.as_ptr() as *const UNICODE_STRING);
            if us.Buffer.is_null() {
                return String::new();
            }
            let sl = std::slice::from_raw_parts(us.Buffer, us.Length as usize / 2);
            String::from_utf16_lossy(sl)
        }
    }

    pub(crate) fn ai_procs() -> Vec<Proc> {
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
        let re = regex::Regex::new(r"[\\/](codex|gemini|kimi|claude-code)[\\/ ]").unwrap();
        let me = std::process::id();
        let mut v = vec![];
        let mut nodes = vec![];
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE {
                return v;
            }
            let mut e: PROCESSENTRY32W = std::mem::zeroed();
            e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut ok = Process32FirstW(snap, &mut e) != 0;
            while ok {
                let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
                let exe = String::from_utf16_lossy(&e.szExeFile[..n]);
                let base = exe.strip_suffix(".exe").or_else(|| exe.strip_suffix(".EXE")).unwrap_or(&exe).to_string();
                let lb = base.to_lowercase();
                if e.th32ProcessID != me {
                    if matches!(lb.as_str(), "claude" | "codex" | "kimi" | "gemini") {
                        v.push(Proc { id: e.th32ProcessID, name: base });
                    } else if lb == "node" {
                        nodes.push(Proc { id: e.th32ProcessID, name: base });
                    }
                }
                ok = Process32NextW(snap, &mut e) != 0;
            }
            CloseHandle(snap);
        }
        for p in nodes {
            if re.is_match(&cmdline(p.id)) {
                v.push(p);
            }
        }
        v
    }

    pub(crate) fn stop(ps: &[Proc]) {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
        for p in ps {
            unsafe {
                let h = OpenProcess(PROCESS_TERMINATE, 0, p.id);
                if !h.is_null() {
                    TerminateProcess(h, 1);
                    CloseHandle(h);
                }
            }
        }
    }

    // ---------------- ปลดล็อก ----------------
    pub fn unlock(ctx: &Ctx) -> i32 {
        let ic = &ctx.ic;
        if !ctx.vault_configured() {
            println!("ยังไม่ได้ตั้งค่าล็อก — พิมพ์ ccrm lock-setup");
            return 1;
        }
        let Some(vc) = vc_exe() else {
            println!("ไม่พบ VeraCrypt — รัน ccrm lock-setup ใหม่เพื่อติดตั้ง");
            return 1;
        };
        if let Some(l) = ctx.vault_letter() {
            sync_links(ctx, l, true);
            println!("{} ปลดล็อกอยู่แล้ว", ic.unlock.trim());
            return 0;
        }
        let Some(l) = free_letter() else {
            println!("ไม่มี drive letter ว่าง");
            return 1;
        };
        for i in 1..=3 {
            let pw = read_pw(&format!("{} รหัสผ่านวอลต์", ic.lock.trim()));
            if pw.is_empty() {
                return 1;
            }
            if vc_mount(&vc, &ctx.vault_file(), l, &pw) {
                sync_links(ctx, l, true);
                println!("{} ปลดล็อกแล้ว", ic.unlock.trim());
                return 0;
            }
            println!("รหัสไม่ถูก ลองใหม่ ({}/3)", i);
        }
        println!("ปลดล็อกไม่สำเร็จ");
        1
    }

    // ---------------- ล็อก ----------------
    /// auto = มาจาก task ตอนเครื่อง sleep — ปิด AI CLI ให้เอง ไม่ใช้ /force (กันคอนเทนเนอร์พัง)
    pub fn lock(ctx: &Ctx, auto: bool) -> i32 {
        let ic = &ctx.ic;
        clear_history(ctx);
        if !ctx.vault_configured() {
            println!("ยังไม่ได้ตั้งค่าล็อก — พิมพ์ ccrm lock-setup");
            return 1;
        }
        if let Some(sr) = std::env::var_os("SystemRoot") {
            let _ = std::env::set_current_dir(sr);
        }
        let Some(l) = ctx.vault_letter() else {
            clear_claude_temp(ctx);
            println!("{} ล็อกอยู่แล้ว", ic.lock.trim());
            return 0;
        };
        // สคริปต์เรียก Sync-VaultLinks (รวมตั้ง ACL) ก่อนล็อก — ACL ไม่มีผลกับการล็อก ข้ามไว้ให้ล็อกเร็ว
        sync_links(ctx, l, false);
        let ai = ai_procs();
        if !ai.is_empty() {
            if !auto {
                println!("AI CLI ยังเปิดอยู่:");
                for p in &ai {
                    println!("  {} {}", p.id, p.name);
                }
                let yn = read_host("ให้ปิดโปรแกรมพวกนี้แล้วล็อกเลยไหม? พิมพ์ y แล้วกด Enter (กด Enter เฉยๆ = ไม่ล็อก)");
                if !yes(&yn) {
                    println!("ยกเลิก — ยังไม่ล็อก");
                    return 1;
                }
            }
            stop(&ai);
            sleep(Duration::from_secs(2));
        }
        let plinks = proj_links(ctx);
        if !vc_dismount(l) {
            sleep(Duration::from_secs(1));
            if !vc_dismount(l) {
                println!("ยังล็อกไม่ได้ — มีโปรแกรมเปิดไฟล์ในวอลต์อยู่ (terminal/editor ที่อยู่ในโฟลเดอร์ ~\\.claude ก็นับ) ปิดก่อนแล้วลองใหม่");
                return 1;
            }
        }
        clear_claude_temp(ctx);
        set_proj_hidden(true, &plinks);
        println!("{} ล็อกแล้ว", ic.lock.trim());
        0
    }

    // ---------------- lock-status ----------------
    fn real(p: &Path) -> String {
        fs::canonicalize(p).map(|r| strip_verbatim(&p2s(&r))).unwrap_or_else(|_| p2s(p))
    }

    pub fn status(ctx: &Ctx) -> i32 {
        let ic = &ctx.ic;
        if !ctx.vault_configured() {
            println!("ยังไม่ได้ตั้งค่าล็อก — พิมพ์ ccrm lock-setup");
            return 0;
        }
        let l = ctx.vault_letter();
        match l {
            Some(l) => println!("{} ปลดล็อกอยู่ (ไดรฟ์ {}:)", ic.unlock.trim(), l),
            None => println!("{} ล็อกอยู่", ic.lock.trim()),
        }
        if let Some(l) = l {
            // ที่เก็บแชทแต่ละค่ายอยู่ไหนจริง — ไม่อยู่ในวอลต์ = ไม่มีไอคอนล็อกหน้าแถว
            let mut roots: Vec<PathBuf> = ctx.claude_roots.clone();
            roots.extend(ctx.codex_roots.iter().cloned());
            roots.push(ctx.home.join(".kimi-code"));
            roots.push(ctx.home.join(".gemini"));
            let pre = format!("{}:\\", l);
            for r in roots {
                if !r.exists() {
                    continue;
                }
                let rd = real(&r);
                let leaf = r.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                let nm = match leaf.to_lowercase().as_str() {
                    ".claude" => "Claude".to_string(),
                    ".codex" => "Codex".to_string(),
                    ".kimi-code" => "Kimi".to_string(),
                    ".gemini" => "Gemini".to_string(),
                    _ => ctx.show_p(&p2s(&r)),
                };
                if starts_with_ci(&rd, &pre) {
                    println!("  {} {:<7} {}", ic.lock.trim(), nm, rd);
                } else {
                    println!("  ⚠ {:<7} {}  (นอกวอลต์ — ccrm lock-setup เพื่อย้ายเข้า)", nm, rd);
                }
            }
        }
        let task = Command::new("schtasks").args(["/query", "/tn", "ccrm-sleeplock"]).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false);
        if task {
            println!("ล็อกอัตโนมัติ (sleep / เปิดเครื่อง): เปิด");
        } else {
            println!("ล็อกอัตโนมัติ: ปิด (ccrm lock-auto on)");
        }
        if let Some(l) = l {
            let pr: Vec<String> = read_lines(&ctx.home.join(".claude").join(".ccrm").join("projects.tsv")).into_iter().filter(|s| !s.is_empty()).collect();
            if !pr.is_empty() {
                println!("{} โปรเจกต์ที่อยู่ในวอลต์:", ic.dir.trim());
                for ln in pr {
                    let a: Vec<&str> = ln.splitn(2, '\t').collect();
                    if a.len() == 2 {
                        println!("   {}  →  {}:\\{}", ctx.show_p(a[0]), l, a[1]);
                    }
                }
            }
        }
        if ctx.home.join(".ccrm-plain-backup").exists() {
            println!("⚠ มีข้อมูลเดิมแบบไม่เข้ารหัสค้างที่ ~\\.ccrm-plain-backup — ใช้งานได้ปกติแล้วสั่ง ccrm lock-cleanup");
        }
        0
    }
}
