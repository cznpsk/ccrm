// phase 3: อัปเดต — ccrm update (กลับเป็นสคริปต์) · ccrm update beta (ตัว Rust รุ่นล่าสุด)
// + เช็ค beta-* ใหม่ตอนเปิด ccrm (ก่อนถามรหัสปลดล็อก) เทียบกับเวอร์ชันของตัวนี้
use crate::ctx::Ctx;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

const RAW: &str = "https://github.com/cznpsk/ccrm/releases/latest/download";
const API: &str = "https://api.github.com/repos/cznpsk/ccrm/releases?per_page=30";
// API สาธารณะจำกัด 60 ครั้ง/ชม. ต่อ IP — เช็คจริงไม่เกินทุก 10 นาที ระหว่างนั้นใช้ค่าที่จำไว้
const CHECK_EVERY: Duration = Duration::from_secs(600);

fn ts() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// mac: exec ตัวติดตั้ง (install.sh เขียนไบนารีใหม่ทับด้วย mv — ทำได้แม้ตัวนี้รันอยู่)
#[cfg(not(windows))]
pub fn run(_ctx: &Ctx, beta: bool) -> i32 {
    use std::os::unix::process::CommandExt;
    let s = format!("curl -fsSL '{RAW}/install.sh?ts={}' | bash{}", ts(), if beta { " -s beta" } else { "" });
    let e = Command::new("bash").arg("-c").arg(s).exec();
    eprintln!("เรียกตัวติดตั้งไม่ได้: {}", e);
    1
}

/// Windows: exe ที่กำลังรันเขียนทับ/ลบไม่ได้แต่เปลี่ยนชื่อได้ — ย้ายเป็น .old ก่อน แล้วค่อยรัน install.ps1
/// กลับเป็นสคริปต์ = ตั้ง task ล็อกอัตโนมัติกลับไปเรียก ccrm-core.ps1 ก่อน (ไม่งั้น task ชี้ ccrm.exe ที่หายไป)
#[cfg(windows)]
pub fn run(ctx: &Ctx, beta: bool) -> i32 {
    let bin = ctx.home.join("bin");
    let exe = bin.join("ccrm.exe");
    if !beta && crate::auto::task_exists() {
        crate::auto::set_sleep_task(true, false, true);
    }
    let mut moved: Option<PathBuf> = None;
    if exe.exists() {
        let mut old = bin.join("ccrm.exe.old");
        if old.exists() && std::fs::remove_file(&old).is_err() {
            old = bin.join(format!("ccrm.exe.old{}", ts()));
        }
        if std::fs::rename(&exe, &old).is_ok() {
            moved = Some(old);
        }
    }
    let ps = format!(
        "$ProgressPreference = 'SilentlyContinue'\n{}\n$u = '{RAW}/install.ps1?ts={}'\n$c = (Invoke-WebRequest -UseBasicParsing -TimeoutSec 30 -Uri $u).Content\nif ($c -is [byte[]]) {{ $c = [System.Text.Encoding]::UTF8.GetString($c) }}\nInvoke-Expression ([string]$c).TrimStart([char]0xFEFF)\n",
        if beta { "$env:CCRM_CHANNEL = 'beta'" } else { "Remove-Item Env:CCRM_CHANNEL -ErrorAction SilentlyContinue" },
        ts()
    );
    let rc = crate::vault::run_ps(&ps, false);
    // ลง beta ไม่สำเร็จ (โหลดไม่ได้) — คืนตัวเดิม ไม่ให้หล่นไปเป็นสคริปต์เงียบๆ
    if beta && !exe.exists() {
        if let Some(o) = &moved {
            let _ = std::fs::rename(o, &exe);
        }
    }
    if !beta && !exe.exists() && !bin.join("ccrm-core.ps1").exists() {
        if let Some(o) = &moved {
            let _ = std::fs::rename(o, &exe);
        }
    }
    rc
}

// ---------------- เช็คเวอร์ชันใหม่ตอนเปิด ----------------
fn cache_file(ctx: &Ctx) -> PathBuf {
    #[cfg(windows)]
    {
        ctx.lad.join("ccrm-latest-beta")
    }
    #[cfg(not(windows))]
    {
        ctx.home.join(".cache").join("ccrm-latest-beta")
    }
}

fn nums(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches("beta-").trim_start_matches('v').split('.').map(|x| x.parse().unwrap_or(0)).collect()
}

fn fetch() -> Option<String> {
    let o = crate::cmd("curl")
        .args(["-fsSL", "--max-time", "3", "-H", "User-Agent: ccrm", "-H", "Accept: application/vnd.github+json", API])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !o.status.success() {
        return None;
    }
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).ok()?;
    v.as_array()?.iter().filter_map(|r| r.get("tag_name")?.as_str()).find(|t| t.starts_with("beta-")).map(str::to_string)
}

/// beta-* ล่าสุด (เน็ตหลุด/เกินโควต้า = ค่าที่จำไว้)
fn latest(ctx: &Ctx) -> Option<String> {
    let cf = cache_file(ctx);
    let fresh = std::fs::metadata(&cf).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map(|e| e < CHECK_EVERY).unwrap_or(false);
    let cached = || std::fs::read_to_string(&cf).ok().map(|s| s.trim().to_string()).filter(|s| s.starts_with("beta-"));
    if fresh {
        return cached();
    }
    match fetch() {
        Some(t) => {
            if let Some(d) = cf.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(&cf, &t);
            Some(t)
        }
        None => cached(),
    }
}

/// มีเวอร์ชันใหม่ — ถามก่อนใช้งาน (ลูกศร + Enter, Esc = ข้าม) · คืนข้อความต่อท้ายหัว fzf
pub fn check(ctx: &Ctx) -> String {
    let Some(tag) = latest(ctx) else { return String::new() };
    if nums(&tag) <= nums(env!("CARGO_PKG_VERSION")) {
        return String::new();
    }
    let ch = crate::pick(
        &[&format!("update\tอัพเดทเป็น {} เลย", tag), &format!("skip\tข้ามไปก่อน (ใช้ {} ต่อ)", crate::VER)],
        "⬆ มีเวอร์ชันใหม่ของ ccrm",
    );
    if ch.starts_with("update") {
        relaunch_after(ctx);
    }
    if cfg!(windows) {
        format!("  |  {} มาแล้ว", tag)
    } else {
        format!("  |  ⬆ {} มาแล้ว", tag)
    }
}

/// อัปเดตเสร็จแล้วเปิด ccrm ตัวใหม่ (curl … | bash แล้ว exec ~/.local/bin/ccrm)
#[cfg(not(windows))]
fn relaunch_after(ctx: &Ctx) {
    use std::os::unix::process::CommandExt;
    let s = format!("curl -fsSL '{RAW}/install.sh?ts={}' | bash -s beta; exec \"$HOME/.local/bin/ccrm\"", ts());
    let _ = ctx;
    let e = Command::new("bash").arg("-c").arg(s).exec();
    eprintln!("เรียกตัวติดตั้งไม่ได้: {}", e);
    std::process::exit(1);
}

#[cfg(windows)]
fn relaunch_after(ctx: &Ctx) {
    run(ctx, true);
    let bin = ctx.home.join("bin");
    let exe = bin.join("ccrm.exe");
    let st = if exe.exists() {
        Command::new(&exe).status()
    } else {
        Command::new("powershell").args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]).arg(bin.join("ccrm-core.ps1")).status()
    };
    std::process::exit(st.ok().and_then(|s| s.code()).unwrap_or(0));
}
