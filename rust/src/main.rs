// ccrm (Rust beta) — phase 1: รายการแชท + fzf + resume · phase 2: lock / unlock / lock-status
// งานที่ยังไม่พอร์ต (ตั้งค่าวอลต์/ย้ายโปรเจกต์/ตัวเฝ้า/อัปเดต) ส่งต่อให้สคริปต์เดิมที่ติดตั้งข้างกัน
//   mac: ccrm-legacy (bash) · Windows: ccrm-core.ps1
mod ctx;
mod list;
mod vault;

use ctx::{p2s, Ctx};
use std::env;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

// release build: CI ตั้ง CCRM_REL=57 → หัวรายการโชว์ v57 + เช็คอัปเดตจาก releases/latest/VERSION · beta ไม่ตั้ง
const REL: Option<&str> = option_env!("CCRM_REL");
const VER: &str = match option_env!("CCRM_VER") {
    Some(v) => v,
    None => concat!("v", env!("CARGO_PKG_VERSION"), "-beta"),
};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let ctx = Ctx::new();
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
        Some("--version") | Some("-V") => println!("ccrm {}", VER),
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
        Some(_) => delegate(&ctx, &args),
    }
}

// ---------------- ส่งต่อให้สคริปต์เดิม ----------------
fn legacy_cmd(ctx: &Ctx) -> Command {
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

#[cfg(windows)]
fn legacy_ps(ctx: &Ctx) -> String {
    format!("powershell -NoProfile -ExecutionPolicy Bypass -File {}", q(&ctx.legacy()))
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

// ---------------- เช็คเวอร์ชันใหม่ตอนเปิด (release เท่านั้น — เหมือนสคริปต์: รอไม่เกิน 3 วิ, เน็ตหลุดใช้ค่าที่จำไว้) ----------------
fn check_update(ctx: &Ctx) {
    let Some(cur) = REL.and_then(|v| v.parse::<u32>().ok()) else { return };
    let cache = if cfg!(windows) {
        PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_default()).join("ccrm-latest.txt")
    } else {
        ctx.home.join(".cache/ccrm-latest")
    };
    let url = format!(
        "https://github.com/cznpsk/ccrm/releases/latest/download/VERSION?ts={}",
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
    );
    let got = cmd("curl")
        .args(["-fsSL", "--max-time", "3", &url])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .and_then(|s| s.parse::<u32>().ok());
    let latest = match got {
        Some(v) => {
            if let Some(d) = cache.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(&cache, format!("{}\n", v));
            Some(v)
        }
        None => std::fs::read_to_string(&cache).ok().and_then(|s| s.trim().parse::<u32>().ok()),
    };
    let Some(latest) = latest else { return };
    if latest <= cur {
        return;
    }
    let a = format!("up\tอัพเดทเป็น v{} เลย", latest);
    let b = format!("skip\tข้ามไปก่อน (ใช้ v{} ต่อ)", cur);
    if pick(&[&a, &b], "⬆ มีเวอร์ชันใหม่ของ ccrm").starts_with("up") {
        delegate(ctx, &["update".to_string()]);
    }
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
    check_update(ctx);
    // ล็อกอยู่ — ปลดก่อน (Enter ว่าง = ออก)
    let mut lock_note = String::new();
    #[cfg(target_os = "macos")]
    vault::heal_lid_plist(ctx);
    if ctx.vault_configured() {
        if !vault_mounted(ctx) {
            println!("{} session ถูกล็อกอยู่ (Enter ว่าง = ออก)", ic.lock.trim());
            if vault::unlock(ctx) != 0 || !vault_mounted(ctx) {
                std::process::exit(1);
            }
            // Enter ที่ค้างจากช่องรหัสจะหลุดเข้า fzf กลายเป็นกด resume — ล้างทิ้งก่อน
            #[cfg(windows)]
            win::flush_input();
        }
        lock_note = format!("  |  {} Ctrl-L=ล็อก", ic.unlock.trim());
    } else if (cfg!(windows) || cfg!(target_os = "macos")) && !ctx.nag_off_file().exists() {
        let ch = pick(
            &["setup\tตั้งค่าเลย (ccrm lock-setup)", "later\tไว้ทีหลัง", "never\tไม่ต้องถามอีก"],
            &format!("{} ใหม่: เข้ารหัส session ทุกค่ายด้วยรหัสผ่าน + ล็อกอัตโนมัติตอน sleep", ic.lock.trim()),
        );
        if ch.starts_with("setup") {
            delegate(ctx, &["lock-setup".to_string()]);
        }
        if ch.starts_with("never") {
            let f = ctx.nag_off_file();
            if let Some(d) = f.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(&f, if cfg!(windows) { "1" } else { "" });
        }
    }

    let h1 = format!("ccrm {}{}  |  Ctrl-N=Claude ใหม่  Ctrl-X=Codex ใหม่", VER, lock_note);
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
        let (l, e) = {
            let ps = legacy_ps(ctx);
            (
                format!("ctrl-l:execute({me} lock <CON >CON)+abort"),
                format!("ctrl-e:execute({ps} -ProjectMove -Target {{1}} -Sel {{2}} <CON >CON)+reload({me} --list)"),
            )
        };
        #[cfg(not(windows))]
        let (l, e) = {
            let lg = q(&ctx.legacy());
            (
                format!("ctrl-l:execute({me} lock > /dev/tty)+abort"),
                format!("ctrl-e:execute({lg} project-move {{1}} {{2}} < /dev/tty > /dev/tty 2>&1)+reload({me} --list)"),
            )
        };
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

/// codex เด้งทันทีเพราะ background daemon พัง/หาย — ลองซ่อม daemon แล้วเปิดใหม่ ไม่ได้ค่อยเปิดแบบ --no-daemon
fn invoke_codex(a: &[&str], env_set: Option<&Path>) -> ! {
    #[cfg(unix)]
    ignore_sigint();
    let mk = |extra: &[&str]| {
        let mut c = cmd("codex");
        c.args(a).args(extra);
        match env_set {
            Some(r) => c.env("CODEX_HOME", r),
            None => c.env_remove("CODEX_HOME"),
        };
        c
    };
    let (code, t) = run_wait(&mut mk(&[]));
    if code == 0 || t > 20.0 {
        std::process::exit(code);
    }
    println!();
    println!("Codex ปิดทันที (exit {}) — ลองซ่อมตัวรันเบื้องหลังแล้วเปิดใหม่...", code);
    if let Ok(o) = cmd("codex").args(["app-server", "daemon", "start"]).stdin(Stdio::null()).output() {
        let all = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        let ls: Vec<&str> = all.lines().collect();
        for l in &ls[ls.len().saturating_sub(3)..] {
            println!("  {}", l);
        }
    }
    let (code, t) = run_wait(&mut mk(&[]));
    if code == 0 || t > 20.0 {
        std::process::exit(code);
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
        "@new-codex" => invoke_codex(&["--yolo"], env::var_os("CODEX_HOME").map(PathBuf::from).as_deref()),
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
            invoke_codex(&["resume", &id, "--yolo"], env_set);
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
mod win {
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

    /// conhost: fzf ปิด processed output ไว้ → \n ขึ้นเป็น ◙ / ESC[ ขึ้นดิบ — เปิด processed+wrap+VT บน CONOUT$ เอง
    pub fn enable_vt() {
        let name: Vec<u16> = "CONOUT$\0".encode_utf16().collect();
        unsafe {
            let h = CreateFileW(name.as_ptr(), GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut());
            if h == INVALID_HANDLE_VALUE || h.is_null() {
                return;
            }
            let mut m = 0u32;
            if GetConsoleMode(h, &mut m) != 0 {
                SetConsoleMode(h, m | 0x7);
            }
            CloseHandle(h);
        }
    }

    pub fn flush_input() {
        unsafe {
            FlushConsoleInputBuffer(GetStdHandle(STD_INPUT_HANDLE));
        }
    }
}
