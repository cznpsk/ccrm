// ccrm (Rust beta) — phase 1: รายการแชท + fzf + resume · phase 2: lock / unlock / lock-status
// phase 3: lock-auto / lid-watch / update + เช็คตอนเปิด (อัปเดต, ตัวเฝ้าพับจอ/task, ACL วอลต์)
// phase 5 + 0.6.0: ทุกคำสั่งเป็น Rust แล้ว (รวม Windows lock-setup / lock-reset) — สคริปต์เดิมข้างกัน
// ใช้แค่เป็นทางสำรอง (พารามิเตอร์ภายในของ ccrm-core.ps1 · ccrm update script)
mod auto;
mod ctx;
mod homefiles;
mod list;
mod proj;
mod setup;
mod update;
mod vault;

use ctx::{p2s, Ctx};
use std::env;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

// release build: CI ตั้ง CCRM_REL=60 (build) + CCRM_VER=v1.60 → หัวรายการโชว์ v1.60 + เช็คอัปเดตจาก releases/latest/VERSION · beta ไม่ตั้ง
const REL: Option<&str> = option_env!("CCRM_REL");
const VER: &str = match option_env!("CCRM_VER") {
    Some(v) => v,
    None => concat!("v", env!("CARGO_PKG_VERSION"), "-beta"),
};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let ctx = Ctx::new();
    // Windows: update เปลี่ยนชื่อ exe ที่รันอยู่เป็น ccrm.exe.old (ลบตอนรันไม่ได้) — รอบถัดไปลบทิ้งเงียบๆ
    // ข้ามคำสั่งภายในที่ fzf เรียกถี่ (--list/--hdr/--tab)
    #[cfg(windows)]
    if !args.first().map(|a| a.starts_with("--")).unwrap_or(false) {
        win::clean_old_exe();
    }
    match args.first().map(String::as_str) {
        None => ui(&ctx),
        Some("--list") => {
            let out = io::stdout();
            let mut l = out.lock();
            let _ = list::write_rows(&ctx, &mut l);
        }
        Some("--hdr") => hdr(&ctx, args.get(1).map(String::as_str).unwrap_or("")),
        Some("--tab") => tab(&ctx, &args[1..]),
        Some("--delete") => delete(args.get(1).map(String::as_str).unwrap_or("")),
        Some("--version") | Some("-V") => match REL {
            Some(b) => println!("ccrm {} (build {})", VER, b),
            None => println!("ccrm {}", VER),
        },
        // phase 2: ล็อก/ปลดล็อกเป็น Rust แล้ว (mac: lock --auto จาก sleepwatcher · Windows: -Auto จาก task)
        Some("lock") => {
            #[cfg(windows)]
            win::init();
            let auto = args[1..].iter().any(|a| a == "--auto" || a.eq_ignore_ascii_case("-auto"));
            std::process::exit(vault::lock(&ctx, auto));
        }
        Some("unlock") => {
            #[cfg(windows)]
            win::init();
            std::process::exit(vault::unlock(&ctx));
        }
        Some("lock-status") => {
            #[cfg(windows)]
            win::init();
            std::process::exit(vault::status(&ctx));
        }
        // phase 3
        Some("lock-auto") => {
            #[cfg(windows)]
            win::init();
            let on = args.get(1).map(String::as_str) != Some("off");
            #[cfg(windows)]
            std::process::exit(auto::lock_auto(on));
            #[cfg(not(windows))]
            std::process::exit(auto::lock_auto(&ctx, on));
        }
        #[cfg(not(windows))]
        Some("lid-watch") => std::process::exit(auto::lid_watch(&ctx)),
        // phase 4
        Some("project-move") => {
            #[cfg(windows)]
            win::init();
            let a = |i: usize| args.get(i).map(String::as_str).unwrap_or("").to_string();
            std::process::exit(proj::project_move(&ctx, &a(1), &a(2)));
        }
        Some("project-out") => {
            #[cfg(windows)]
            win::init();
            std::process::exit(proj::project_out(&ctx, args.get(1).map(String::as_str).unwrap_or("")));
        }
        Some("lock-projects") => {
            #[cfg(windows)]
            win::init();
            std::process::exit(proj::lock_projects(&ctx, &args[1..]));
        }
        Some("lock-setup") => std::process::exit(setup::setup(&ctx)),
        Some("lock-reset") => std::process::exit(setup::reset(&ctx)),
        Some("lock-cleanup") => {
            #[cfg(windows)]
            win::init();
            std::process::exit(proj::cleanup(&ctx));
        }
        Some("update") => {
            #[cfg(windows)]
            win::init();
            // ccrm update [beta|script] — ส่งช่องทางต่อให้ตัวติดตั้ง (ไม่ระบุ = ตัวปกติ)
            let ch = match args.get(1).map(String::as_str) {
                Some("beta") => "beta",
                Some("script") => "script",
                _ => "",
            };
            std::process::exit(update::run(&ctx, ch));
        }
        // พารามิเตอร์ภายในของ ccrm-core.ps1 (fzf ของสคริปต์เรียกตัวเอง) — ส่งต่อให้สคริปต์ (ทางสำรองเท่านั้น)
        Some(a) if is_script_flag(a) => delegate(&ctx, &args),
        // คำอื่น (เช่น ccrm claude) — สคริปต์ทั้งสองไม่ได้ใช้ ตกไปที่หน้ารายการปกติ เหมือนเดิม
        Some(_) => ui(&ctx),
    }
}

// ---------------- ส่งต่อให้สคริปต์เดิม ----------------
fn is_script_flag(a: &str) -> bool {
    cfg!(windows) && ["-listonly", "-previewline", "-tabtransform", "-deletepath", "-projectmove"].contains(&a.to_ascii_lowercase().as_str())
}

pub(crate) fn legacy_cmd(ctx: &Ctx) -> Command {
    let l = ctx.legacy();
    if !l.is_file() {
        eprintln!("ไม่พบสคริปต์เดิม ({}) — ติดตั้งใหม่: {}", p2s(&l), if REL.is_some() { "ccrm update" } else { "ccrm update beta" });
        std::process::exit(1);
    }
    #[cfg(windows)]
    {
        let mut c = Command::new(which("powershell").unwrap_or_else(|| PathBuf::from("powershell")));
        c.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]).arg(l);
        c
    }
    #[cfg(not(windows))]
    {
        Command::new(l)
    }
}

fn delegate(ctx: &Ctx, args: &[String]) -> ! {
    #[cfg(windows)]
    win::init();
    let mut c = legacy_cmd(ctx);
    c.args(args);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let e = c.exec();
        eprintln!("เรียกสคริปต์เดิมไม่ได้: {}", e);
        std::process::exit(1);
    }
    #[cfg(not(unix))]
    {
        let code = c.status().ok().and_then(|s| s.code()).unwrap_or(1);
        std::process::exit(code);
    }
}

// ---------------- คำสั่งย่อยที่ fzf เรียก ----------------
/// transform-header: บรรทัด 1-2 = หัว, บรรทัด 3 = โฟลเดอร์ของแถวที่ชี้อยู่
fn hdr(ctx: &Ctx, cwd: &str) {
    let n = env::var("FZF_TOTAL_COUNT").unwrap_or_default();
    let h1 = env::var("CCRM_H1").unwrap_or_default();
    let h2 = env::var("CCRM_H2").unwrap_or_default();
    print!("รวม {} sessions  |  {}\n{}\n{} {}", n, h1, h2, ctx.ic.open, cwd);
}

/// Tab: ติ๊กแถวเดียวแล้วกดซ้ำบนแถวเดิม = ลบ, นอกนั้น = สลับติ๊ก
fn tab(ctx: &Ctx, a: &[String]) {
    let cur = a.first().map(String::as_str).unwrap_or("");
    let sel: Vec<&str> = a.iter().skip(1).skip_while(|s| s.as_str() != "--").skip(1).map(String::as_str).collect();
    let cnt: u64 = env::var("FZF_SELECT_COUNT").ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    if cnt > 0 && sel.len() == 1 && sel[0] == cur {
        let q = self_q(ctx);
        print!("execute-silent({q} --delete {{1}})+reload({q} --list)+clear-selection");
    } else {
        print!("clear-selection+toggle");
    }
}

fn delete(p: &str) {
    if p.is_empty() {
        return;
    }
    let p = Path::new(p);
    match std::fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => {
            let _ = std::fs::remove_dir_all(p);
        }
        Ok(_) => {
            let _ = std::fs::remove_file(p);
        }
        Err(_) => {}
    }
}

// ---------------- quoting สำหรับคำสั่งใน bind ของ fzf ----------------
fn q(p: &Path) -> String {
    let s = p2s(p);
    if cfg!(windows) {
        format!("\"{}\"", s)
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}

fn self_q(ctx: &Ctx) -> String {
    q(&ctx.exe)
}

// ---------------- หา exe ใน PATH (Windows ต้องดู PATHEXT — claude/codex จาก npm เป็น .cmd) ----------------
fn which(name: &str) -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    let exts: Vec<String> = if cfg!(windows) {
        env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into()).split(';').filter(|s| !s.is_empty()).map(str::to_string).collect()
    } else {
        vec![String::new()]
    };
    for d in env::split_paths(&paths) {
        for e in &exts {
            let p = d.join(format!("{}{}", name, e));
            if p.is_file() {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if std::fs::metadata(&p).map(|m| m.permissions().mode() & 0o111 == 0).unwrap_or(true) {
                        continue;
                    }
                }
                return Some(p);
            }
        }
    }
    None
}

fn cmd(name: &str) -> Command {
    Command::new(which(name).unwrap_or_else(|| PathBuf::from(name)))
}

// ---------------- หน้าหลัก ----------------
fn vault_mounted(ctx: &Ctx) -> bool {
    #[cfg(windows)]
    {
        ctx.vault_letter().is_some()
    }
    #[cfg(not(windows))]
    {
        ctx.vault_mounted()
    }
}

fn pick(items: &[&str], header: &str) -> String {
    let Ok(mut c) = cmd("fzf")
        .args(["--delimiter=\t", "--with-nth=2..", "--no-multi", "--reverse", "--no-info", "--height=~6", "--prompt=เลือก> "])
        .arg(format!("--header={}", header))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
    else {
        return String::new();
    };
    if let Some(mut i) = c.stdin.take() {
        let _ = i.write_all((items.join("\n") + "\n").as_bytes());
    }
    let out = c.wait_with_output().map(|o| o.stdout).unwrap_or_default();
    #[cfg(windows)]
    win::enable_vt();
    String::from_utf8_lossy(&out).trim_start_matches('\u{feff}').to_string()
}

fn ui(ctx: &Ctx) {
    // ตั้งโหมดจอเฉพาะตอนเปิดหน้าหลัก — --list/--hdr/--tab ที่ fzf เรียกถี่ ไม่ต้องแตะ (เหมือน ccrm-core.ps1)
    #[cfg(windows)]
    win::init();
    if which("fzf").is_none() {
        if cfg!(windows) {
            println!("ไม่พบ fzf ติดตั้งก่อน: winget install -e --id junegunn.fzf");
        } else {
            println!("ไม่พบ fzf ติดตั้งก่อน: brew install fzf");
        }
        std::process::exit(1);
    }
    let ic = &ctx.ic;
    // มีเวอร์ชันใหม่ — ถามก่อนใช้งาน (ก่อนถามรหัสปลดล็อกด้วย)
    let update_note = update::check(ctx);
    // ล็อกอยู่ — ปลดก่อน (Enter ว่าง = ออก)
    let mut lock_note = String::new();
    #[cfg(target_os = "macos")]
    vault::heal_lid_plist(ctx);
    if ctx.vault_configured() {
        // mac: ตั้งก่อน v31 ไม่มีตัวเฝ้าพับจอ · Windows: ตั้งก่อน v29 ไม่มีล็อกตอนเข้าสู่ระบบ / task ยังเรียกสคริปต์
        auto::startup(ctx);
        let mut fresh = false;
        if !vault_mounted(ctx) {
            println!("{} session ถูกล็อกอยู่ (Enter ว่าง = ออก)", ic.lock.trim());
            if vault::unlock(ctx) != 0 || !vault_mounted(ctx) {
                std::process::exit(1);
            }
            fresh = true;
            // Enter ที่ค้างจากช่องรหัสจะหลุดเข้า fzf กลายเป็นกด resume — ล้างทิ้งก่อน
            #[cfg(windows)]
            win::flush_input();
        }
        // วอลต์ที่ตั้งก่อน v35 — ACL ยังเปิดให้ Users (codex ไม่ยอมทำงาน) · เพิ่งปลดล็อก = unlock ตั้งให้แล้ว
        #[cfg(windows)]
        if !fresh {
            if let Some(l) = ctx.vault_letter() {
                vault::protect_vault_dirs(l);
            }
        }
        let _ = fresh;
        lock_note = format!("  |  {} Ctrl-L=ล็อก", ic.unlock.trim());
    } else if (cfg!(windows) || cfg!(target_os = "macos")) && !ctx.nag_off_file().exists() {
        let ch = pick(
            &["setup\tตั้งค่าเลย (ccrm lock-setup)", "later\tไว้ทีหลัง", "never\tไม่ต้องถามอีก"],
            &format!("{} ใหม่: เข้ารหัส session ทุกค่ายด้วยรหัสผ่าน + ล็อกอัตโนมัติตอน sleep", ic.lock.trim()),
        );
        if ch.starts_with("setup") {
            std::process::exit(setup::setup(ctx));
        }
        if ch.starts_with("never") {
            let f = ctx.nag_off_file();
            if let Some(d) = f.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(&f, if cfg!(windows) { "1" } else { "" });
        }
    }

    let h1 = format!("ccrm {}{}  |  Ctrl-N=Claude ใหม่  Ctrl-X=Codex ใหม่{}", VER, lock_note, update_note);
    let mut h2 = if lock_note.is_empty() {
        "Enter=resume  Tab=เลือกลบ (กด Tab อีกครั้งยืนยัน)  Ctrl-A=รีเฟรช  Esc=ยกเลิก".to_string()
    } else {
        format!("Enter=resume  Ctrl-E=ย้ายโปรเจกต์เข้า/ออกวอลต์ {}  Tab=ลบ (กด 2 ครั้ง)  Ctrl-A=รีเฟรช  Esc=ยกเลิก", ic.dir.trim())
    };
    if !lock_note.is_empty() && !ic.emoji {
        h2.push_str(&format!("   {}=แชทในวอลต์ {}=โฟลเดอร์ในวอลต์", ic.lock.trim(), ic.dir.trim()));
    }

    let me = self_q(ctx);
    let hdr_cmd = format!("transform-header:{me} --hdr {{6}}");
    let mut fa: Vec<String> = vec![
        "--multi".into(),
        "--delimiter=\t".into(),
        "--with-nth=2..5".into(),
        format!("--header=กำลังโหลด...  |  {}\n{}", h1, h2),
        "--bind".into(),
        format!("load:{}", hdr_cmd),
        "--bind".into(),
        format!("focus:{}", hdr_cmd),
        "--preview-window=hidden".into(),
        "--tabstop=1".into(),
        "--bind".into(),
        format!("ctrl-a:reload({me} --list)"),
        "--bind".into(),
        "ctrl-n:print(@new-claude)+accept".into(),
        "--bind".into(),
        "ctrl-x:print(@new-codex)+accept".into(),
        "--bind".into(),
        format!("tab:transform:{me} --tab {{1}} -- {{+1}}"),
    ];
    if !lock_note.is_empty() {
        // execute+abort ไม่ใช่ become — output ของ lock ห้ามไหลไปเป็นผลลัพธ์ของ fzf
        #[cfg(windows)]
        let (l, e) = (
            format!("ctrl-l:execute({me} lock <CON >CON)+abort"),
            format!("ctrl-e:execute({me} project-move {{1}} {{2}} <CON >CON)+reload({me} --list)"),
        );
        #[cfg(not(windows))]
        let (l, e) = (
            format!("ctrl-l:execute({me} lock > /dev/tty)+abort"),
            format!("ctrl-e:execute({me} project-move {{1}} {{2}} < /dev/tty > /dev/tty 2>&1)+reload({me} --list)"),
        );
        fa.extend(["--bind".into(), l, "--bind".into(), e]);
    }

    let mut child = match cmd("fzf").args(&fa).env("CCRM_H1", &h1).env("CCRM_H2", &h2).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn() {
        Ok(c) => c,
        Err(e) => {
            println!("เปิด fzf ไม่ได้: {}", e);
            std::process::exit(1);
        }
    };
    // stream เข้า fzf — UI เปิดทันที รายการทยอยขึ้นระหว่างสแกน (เลือกก่อนสแกนจบ = เขียนต่อไม่ได้ ก็หยุด)
    let stdin = child.stdin.take();
    let feeder = std::thread::scope(|s| {
        let h = s.spawn(move || {
            if let Some(mut w) = stdin {
                let _ = list::write_rows(ctx, &mut w);
            }
        });
        let mut out = vec![];
        if let Some(mut so) = child.stdout.take() {
            let _ = so.read_to_end(&mut out);
        }
        let _ = child.wait();
        let _ = h.join();
        out
    });
    #[cfg(windows)]
    win::enable_vt();
    let picked = String::from_utf8_lossy(&feeder).trim_start_matches('\u{feff}').to_string();
    let first = picked.lines().next().unwrap_or("").trim_end_matches('\r').to_string();
    if first.is_empty() {
        // Ctrl-L ล็อกแล้ว fzf ล้างจอทิ้ง — บอกผลอีกที
        if !lock_note.is_empty() && !vault_mounted(ctx) {
            println!("{} ล็อกแล้ว", ic.lock.trim());
        }
        return;
    }
    resume(ctx, &first);
}

// ---------------- resume ----------------
#[cfg(unix)]
fn ignore_sigint() {
    extern "C" fn noop(_: libc::c_int) {}
    // handler (ไม่ใช่ SIG_IGN) — ลูกที่ exec แล้วกลับเป็นค่าปกติ, ตัวเราไม่ตายตอนกด Ctrl-C ในลูก
    unsafe {
        libc::signal(libc::SIGINT, noop as extern "C" fn(libc::c_int) as libc::sighandler_t);
        libc::signal(libc::SIGQUIT, noop as extern "C" fn(libc::c_int) as libc::sighandler_t);
    }
}

/// เปิด AI แทนที่ตัวเอง (mac exec / Windows รอจบแล้วออกด้วย exit code เดียวกัน)
fn launch(mut c: Command) -> ! {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let e = c.exec();
        eprintln!("เปิดไม่ได้: {}", e);
        std::process::exit(127);
    }
    #[cfg(not(unix))]
    {
        let code = match c.status() {
            Ok(s) => s.code().unwrap_or(1),
            Err(e) => {
                eprintln!("เปิดไม่ได้: {}", e);
                127
            }
        };
        std::process::exit(code);
    }
}

fn run_wait(c: &mut Command) -> (i32, f64) {
    let t0 = Instant::now();
    let code = match c.status() {
        Ok(s) => s.code().unwrap_or(1),
        Err(e) => {
            eprintln!("เปิด codex ไม่ได้: {}", e);
            127
        }
    };
    (code, t0.elapsed().as_secs_f64())
}

/// รันคำสั่ง codex แบบจับผล มีเวลาจำกัด (ตัวรันเบื้องหลังค้าง ต้องไม่ทำให้ ccrm ค้างตาม) — None = เรียกไม่ได้/เกินเวลา
fn codex_out(args: &[&str], env_set: Option<&Path>, secs: u64) -> Option<(bool, String)> {
    let mut c = cmd("codex");
    c.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    match env_set {
        Some(r) => c.env("CODEX_HOME", r),
        None => c.env_remove("CODEX_HOME"),
    };
    let mut ch = c.spawn().ok()?;
    let (mut so, mut se) = (ch.stdout.take()?, ch.stderr.take()?);
    let t_out = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = so.read_to_end(&mut b);
        b
    });
    let t_err = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = se.read_to_end(&mut b);
        b
    });
    let t0 = Instant::now();
    let st = loop {
        match ch.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if t0.elapsed().as_secs() >= secs => {
                let _ = ch.kill();
                let _ = ch.wait();
                return None;
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(20)),
            Err(_) => return None,
        }
    };
    let mut all = String::from_utf8_lossy(&t_out.join().unwrap_or_default()).into_owned();
    all.push_str(&String::from_utf8_lossy(&t_err.join().unwrap_or_default()));
    Some((st.success(), all))
}

fn print_tail(s: &str, n: usize) {
    let ls: Vec<&str> = s.lines().filter(|l| !l.trim().is_empty()).collect();
    for l in &ls[ls.len().saturating_sub(n)..] {
        println!("  {}", l);
    }
}

/// ลายนิ้วมือของตัวโปรแกรม codex ที่ติดตั้ง — เปลี่ยนเมื่ออัปเดต codex (npm/brew/ตัวเดี่ยว) โดยไม่ต้องรัน codex
fn codex_fingerprint(env_set: Option<&Path>) -> Option<String> {
    let exe = which("codex")?;
    let real = std::fs::canonicalize(&exe).unwrap_or_else(|_| exe.clone());
    let mut cands: Vec<PathBuf> = Vec::new();
    // npm (Mac/Linux): bin/codex → node_modules/@openai/codex/bin/codex.js
    if let Some(pkg) = real.parent().and_then(Path::parent) {
        cands.push(pkg.join("package.json"));
    }
    // npm (Windows): %APPDATA%\npm\codex.cmd + node_modules\@openai\codex
    if let Some(d) = exe.parent() {
        cands.push(d.join("node_modules").join("@openai").join("codex").join("package.json"));
    }
    cands.push(real.clone());
    let f = cands.into_iter().find(|p| p.is_file())?;
    let m = std::fs::metadata(&f).ok()?;
    let mt = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some(format!("{}|{}|{}|{}", env_set.map(p2s).unwrap_or_default(), p2s(&f), mt, m.len()))
}

fn codex_daemon_cache(ctx: &Ctx) -> PathBuf {
    #[cfg(windows)]
    {
        ctx.lad.join("ccrm-codex-daemon")
    }
    #[cfg(not(windows))]
    {
        ctx.home.join(".cache").join("ccrm-codex-daemon")
    }
}

/// ตัวรันเบื้องหลังของ codex (app-server daemon) ไม่อัปเดตตามตัวโปรแกรม — อัปเดต codex แล้วยังได้รุ่นเก่า
/// เช็กเฉพาะครั้งแรกหลังตัวโปรแกรม codex เปลี่ยน (ลายนิ้วมือไฟล์ ไม่ต้องรัน codex) · รุ่นไม่ตรง = daemon update ก่อนเปิด
fn codex_daemon_sync(ctx: &Ctx, env_set: Option<&Path>) {
    if env::var_os("CCRM_NO_DAEMON_CHECK").is_some() {
        return;
    }
    // ที่เก็บของ codex ต้องเปิดอยู่ (วอลต์ล็อก = ~/.codex หาย) — ไม่งั้นข้าม ให้ codex แจ้งเอง
    let home = env_set.map(Path::to_path_buf).unwrap_or_else(|| ctx.home.join(".codex"));
    if !home.is_dir() {
        return;
    }
    let Some(fp) = codex_fingerprint(env_set) else { return };
    let cache = codex_daemon_cache(ctx);
    let lines: Vec<String> = std::fs::read_to_string(&cache).unwrap_or_default().lines().map(String::from).collect();
    if lines.contains(&fp) {
        return;
    }
    let remember = || {
        let key = fp.split('|').next().unwrap_or("").to_string();
        let mut keep: Vec<String> = lines.iter().filter(|l| l.split('|').next().unwrap_or("") != key).cloned().collect();
        keep.push(fp.clone());
        if let Some(d) = cache.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(&cache, keep.join("\n") + "\n");
    };
    let Some((ok, out)) = codex_out(&["app-server", "daemon", "version"], env_set, 10) else { return };
    let j: serde_json::Value = out.lines().find_map(|l| serde_json::from_str(l.trim()).ok()).unwrap_or(serde_json::Value::Null);
    let Some(cli) = j["cliVersion"].as_str().filter(|s| !s.is_empty()) else {
        // codex รุ่นที่ไม่มีคำสั่ง daemon — ไม่ต้องทำอะไร (จำไว้ ไม่ต้องลองอีก)
        if !ok || j.is_null() {
            let lo = out.to_lowercase();
            if lo.contains("unrecognized") || lo.contains("unexpected argument") || lo.contains("invalid value") {
                remember();
            }
        }
        return;
    };
    let mut old: Vec<String> = Vec::new();
    for k in ["appServerVersion", "managedCodexVersion"] {
        if let Some(v) = j[k].as_str().filter(|v| !v.is_empty() && *v != cli) {
            if !old.contains(&v.to_string()) {
                old.push(v.to_string());
            }
        }
    }
    if old.is_empty() {
        remember();
        return;
    }
    println!("อัปเดตตัวรันเบื้องหลังของ Codex ({} → {}) ...", old.join(", "), cli);
    match codex_out(&["app-server", "daemon", "update"], env_set, 180) {
        Some((true, _)) => {
            // ยืนยันว่าตรงแล้วจริง ค่อยจำ — ไม่ตรงรอบหน้าลองใหม่
            let fixed = codex_out(&["app-server", "daemon", "version"], env_set, 10)
                .and_then(|(_, o)| o.lines().find_map(|l| serde_json::from_str::<serde_json::Value>(l.trim()).ok()))
                .map(|v| ["appServerVersion", "managedCodexVersion"].iter().all(|k| v[*k].as_str().is_none_or(|x| x.is_empty() || x == cli)))
                .unwrap_or(false);
            if fixed {
                remember();
            }
        }
        Some((false, o)) => {
            println!("อัปเดตไม่สำเร็จ — เปิด Codex ต่อ:");
            print_tail(&o, 3);
        }
        None => println!("อัปเดตนานเกินไป — ข้าม เปิด Codex ต่อ"),
    }
}

/// codex เด้งทันทีเพราะ background daemon พัง/เก่า/หาย — daemon update ก่อน → daemon start → --no-daemon
fn invoke_codex(ctx: &Ctx, a: &[&str], env_set: Option<&Path>) -> ! {
    #[cfg(unix)]
    ignore_sigint();
    codex_daemon_sync(ctx, env_set);
    let mk = |extra: &[&str]| {
        let mut c = cmd("codex");
        c.args(a).args(extra);
        match env_set {
            Some(r) => c.env("CODEX_HOME", r),
            None => c.env_remove("CODEX_HOME"),
        };
        c
    };
    let (mut code, t) = run_wait(&mut mk(&[]));
    if code == 0 || t > 20.0 {
        std::process::exit(code);
    }
    for (sub, msg) in [("update", "อัปเดตตัวรันเบื้องหลัง"), ("start", "เปิดตัวรันเบื้องหลังใหม่")] {
        println!();
        println!("Codex ปิดทันที (exit {}) — ลอง{}แล้วเปิดใหม่...", code, msg);
        let ok = match codex_out(&["app-server", "daemon", sub], env_set, 180) {
            Some((ok, o)) => {
                print_tail(&o, 3);
                ok
            }
            None => false,
        };
        if !ok {
            continue;
        }
        let (c2, t) = run_wait(&mut mk(&[]));
        if c2 == 0 || t > 20.0 {
            std::process::exit(c2);
        }
        code = c2;
    }
    println!();
    println!("ยังไม่ได้ — เปิดแบบไม่ใช้ตัวรันเบื้องหลัง (--no-daemon)...");
    let (code, _) = run_wait(&mut mk(&["--no-daemon"]));
    if code != 0 {
        println!();
        print!("Codex เปิดไม่ได้ (exit {}) — แคปข้อความข้างบนส่งมา แล้วกด Enter", code);
        let _ = io::stdout().flush();
        let mut s = String::new();
        let _ = io::stdin().read_line(&mut s);
    }
    std::process::exit(code);
}

fn json_file(p: &Path) -> serde_json::Value {
    std::fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(serde_json::Value::Null)
}

fn cd(dir: &str) {
    if !dir.is_empty() {
        let _ = env::set_current_dir(dir);
    }
}

fn resume(ctx: &Ctx, picked: &str) {
    match picked {
        "@new-claude" => launch({
            let mut c = cmd("claude");
            c.arg("--dangerously-skip-permissions");
            c
        }),
        "@new-codex" => invoke_codex(ctx, &["--yolo"], env::var_os("CODEX_HOME").map(PathBuf::from).as_deref()),
        _ => {}
    }
    let mut f = picked.split('\t');
    let spath = PathBuf::from(f.next().unwrap_or(""));
    let tag: String = f.next().unwrap_or("").chars().filter(|c| c.is_ascii_lowercase()).collect();
    let fname = spath.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    match tag.as_str() {
        "codex" => {
            let Some(id) = list::uuid_re().find(&fname).map(|m| m.as_str().to_string()) else {
                println!("หา session id ไม่เจอ");
                std::process::exit(1);
            };
            // เปิดด้วยที่เก็บที่ session นั้นอยู่ (ที่ปกติหรือที่ตั้งผ่าน CODEX_HOME)
            let root = list::codex_root(&spath);
            let def = ctx.home.join(".codex");
            let env_set = if ctx::same_path(&p2s(&root), &p2s(&def)) { None } else { Some(root.as_path()) };
            invoke_codex(ctx, &["resume", &id, "--yolo"], env_set);
        }
        "kimi" => {
            let st = json_file(&spath.join("state.json"));
            let wd = [&st["cwd"], &st["workDir"]].into_iter().find_map(|v| v.as_str().filter(|s| !s.is_empty())).unwrap_or("");
            cd(wd);
            let mut c = cmd("kimi");
            c.args(["-r", &fname, "--yolo"]);
            launch(c);
        }
        "gemini" => {
            let pr = spath.parent().and_then(Path::parent).map(|d| d.join(".project_root"));
            let root = pr.and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
            cd(if cfg!(windows) { root.trim() } else { root.trim_end_matches('\n') });
            let mut c = cmd("gemini");
            c.arg("--session-file").arg(&spath).arg("-y");
            launch(c);
        }
        _ => {
            let id = spath.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let root = spath.parent().and_then(Path::parent).and_then(Path::parent).map(Path::to_path_buf).unwrap_or_default();
            let def = ctx.home.join(".claude");
            let mut c = cmd("claude");
            if !ctx::same_path(&p2s(&root), &p2s(&def)) {
                c.env("CLAUDE_CONFIG_DIR", &root);
            } else if cfg!(windows) {
                // session อยู่ที่ปกติ แต่ตัวแปรชี้ที่อื่น — มีวอลต์ .claude.json อยู่ใน ~\.claude ไม่มีก็ใช้ค่าเริ่มต้นของ Claude
                if let Some(v) = env::var_os("CLAUDE_CONFIG_DIR").filter(|v| !v.is_empty()) {
                    let v = p2s(Path::new(&v));
                    if !ctx::same_path(v.trim_end_matches('\\'), &p2s(&def)) {
                        if ctx.vault_configured() {
                            c.env("CLAUDE_CONFIG_DIR", &def);
                        } else {
                            c.env_remove("CLAUDE_CONFIG_DIR");
                        }
                    }
                }
            } else {
                c.env_remove("CLAUDE_CONFIG_DIR");
            }
            c.args(["--resume", &id, "--dangerously-skip-permissions"]);
            launch(c);
        }
    }
}

#[cfg(windows)]
pub(crate) mod win {
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    use windows_sys::Win32::System::Console::{
        FlushConsoleInputBuffer, GetConsoleMode, GetStdHandle, SetConsoleCP, SetConsoleMode, SetConsoleOutputCP, STD_INPUT_HANDLE,
    };

    pub fn init() {
        unsafe {
            SetConsoleOutputCP(65001);
            SetConsoleCP(65001);
        }
        enable_vt();
    }

    /// ลบ ccrm.exe.old* ข้างตัว exe (best effort) — ไม่แตะไฟล์ที่กำลังรันอยู่ (ตัวมันเองตอนเพิ่งอัปเดต)
    pub fn clean_old_exe() {
        let Ok(me) = std::env::current_exe() else { return };
        let Some(dir) = me.parent() else { return };
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let me_l = me.to_string_lossy().to_lowercase();
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_lowercase();
            if !n.starts_with("ccrm.exe.old") {
                continue;
            }
            let p = e.path();
            if p.to_string_lossy().to_lowercase() == me_l {
                continue;
            }
            let _ = std::fs::remove_file(&p);
        }
    }

    static OLD_MODE: AtomicU32 = AtomicU32::new(u32::MAX);
    static VT_ON: AtomicBool = AtomicBool::new(false);

    fn conout<T>(f: impl FnOnce(windows_sys::Win32::Foundation::HANDLE) -> T) -> Option<T> {
        let name: Vec<u16> = "CONOUT$\0".encode_utf16().collect();
        unsafe {
            let h = CreateFileW(name.as_ptr(), GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut());
            if h == INVALID_HANDLE_VALUE || h.is_null() {
                return None;
            }
            let r = f(h);
            CloseHandle(h);
            Some(r)
        }
    }

    /// conhost: fzf ปิด processed output ไว้ → \n ขึ้นเป็น ◙ / ESC[ ขึ้นดิบ — เปิด processed+wrap+VT บน CONOUT$ เอง
    /// (Enable-ConsoleVt) จำโหมดเดิมไว้ให้ restore_mode · VT เปิดไม่ได้ (conhost เก่า) = vt_on() เป็น false
    pub fn enable_vt() {
        conout(|h| unsafe {
            let mut m = 0u32;
            if GetConsoleMode(h, &mut m) != 0 {
                let _ = OLD_MODE.compare_exchange(u32::MAX, m, Ordering::SeqCst, Ordering::SeqCst);
                if SetConsoleMode(h, m | 0x7) != 0 {
                    let mut c = 0u32;
                    GetConsoleMode(h, &mut c);
                    VT_ON.store(c & 4 != 0, Ordering::SeqCst);
                } else {
                    SetConsoleMode(h, m | 1);
                }
            }
        });
    }

    pub fn vt_on() -> bool {
        VT_ON.load(Ordering::SeqCst)
    }

    /// Restore-ConsoleMode
    pub fn restore_mode() {
        let m = OLD_MODE.load(Ordering::SeqCst);
        if m != u32::MAX {
            conout(|h| unsafe { SetConsoleMode(h, m) });
        }
    }

    /// ความกว้างหน้าต่าง console ($Host.UI.RawUI.WindowSize.Width)
    pub fn width() -> i64 {
        use windows_sys::Win32::System::Console::{GetConsoleScreenBufferInfo, CONSOLE_SCREEN_BUFFER_INFO};
        conout(|h| unsafe {
            let mut i: CONSOLE_SCREEN_BUFFER_INFO = std::mem::zeroed();
            if GetConsoleScreenBufferInfo(h, &mut i) != 0 {
                (i.srWindow.Right - i.srWindow.Left + 1) as i64
            } else {
                0
            }
        })
        .filter(|w| *w > 0)
        .unwrap_or(80)
    }

    pub fn flush_input() {
        unsafe {
            FlushConsoleInputBuffer(GetStdHandle(STD_INPUT_HANDLE));
        }
    }
}
