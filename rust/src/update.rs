// phase 3: อัปเดต — ช่องทางเดียวกับสคริปต์ v57: ccrm update (ตัวปกติ) · ccrm update beta · ccrm update script (สคริปต์อย่างเดียว)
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
pub fn run(_ctx: &Ctx, channel: &str) -> i32 {
    use std::os::unix::process::CommandExt;
    let s = format!("curl -fsSL '{RAW}/install.sh?ts={}' | bash{}", ts(), if channel.is_empty() { String::new() } else { format!(" -s {}", channel) });
    let e = Command::new("bash").arg("-c").arg(s).exec();
    eprintln!("เรียกตัวติดตั้งไม่ได้: {}", e);
    1
}

/// Windows: exe ที่กำลังรันเขียนทับ/ลบไม่ได้แต่เปลี่ยนชื่อได้ — ย้ายเป็น .old ก่อน แล้วค่อยรัน install.ps1
/// script = ตั้ง task ล็อกอัตโนมัติกลับไปเรียก ccrm-core.ps1 ก่อน (ไม่งั้น task ชี้ ccrm.exe ที่หายไป)
#[cfg(windows)]
pub fn run(ctx: &Ctx, channel: &str) -> i32 {
    let bin = ctx.home.join("bin");
    let exe = bin.join("ccrm.exe");
    let script = channel == "script";
    if script && crate::auto::task_exists() {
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
        if channel.is_empty() { "Remove-Item Env:CCRM_CHANNEL -ErrorAction SilentlyContinue".to_string() } else { format!("$env:CCRM_CHANNEL = '{}'", channel) },
        ts()
    );
    let rc = crate::vault::run_ps(&ps, false);
    // ลงตัว Rust ไม่สำเร็จ (โหลดไม่ได้) — คืนตัวเดิม ไม่ให้หล่นไปเป็นสคริปต์เงียบๆ
    if !script && !exe.exists() {
        if let Some(o) = &moved {
            let _ = std::fs::rename(o, &exe);
        }
    }
    if script && !exe.exists() && !bin.join("ccrm-core.ps1").exists() {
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

/// ตัว release (CCRM_REL): เทียบกับ releases/latest/VERSION เหมือนสคริปต์ (รอไม่เกิน 3 วิ, เน็ตหลุดใช้ค่าที่จำไว้)
fn latest_rel(ctx: &Ctx) -> Option<u32> {
    #[cfg(windows)]
    let cache = ctx.lad.join("ccrm-latest.txt");
    #[cfg(not(windows))]
    let cache = ctx.home.join(".cache/ccrm-latest");
    let got = crate::cmd("curl")
        .args(["-fsSL", "--max-time", "3", &format!("{RAW}/VERSION?ts={}", ts())])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .and_then(|s| s.parse::<u32>().ok());
    match got {
        Some(v) => {
            if let Some(d) = cache.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(&cache, format!("{}\n", v));
            Some(v)
        }
        None => std::fs::read_to_string(&cache).ok().and_then(|s| s.trim().parse::<u32>().ok()),
    }
}

/// มีเวอร์ชันใหม่ — ถามก่อนใช้งาน (ลูกศร + Enter, Esc = ข้าม) · คืนข้อความต่อท้ายหัว fzf
/// release = เทียบ releases/latest/VERSION → อัปเดตเป็นตัวปกติ · beta = เทียบ beta-* ล่าสุด → อัปเดต beta
pub fn check(ctx: &Ctx) -> String {
    if let Some(cur) = crate::REL.and_then(|v| v.parse::<u32>().ok()) {
        let Some(latest) = latest_rel(ctx) else { return String::new() };
        if latest <= cur {
            return String::new();
        }
        let ch = crate::pick(&[&format!("up\tอัพเดทเป็น v1.{} เลย", latest), &format!("skip\tข้ามไปก่อน (ใช้ v1.{} ต่อ)", cur)], "⬆ มีเวอร์ชันใหม่ของ ccrm");
        if ch.starts_with("up") {
            relaunch_after(ctx, "");
        }
        return if cfg!(windows) { format!("  |  v1.{} มาแล้ว", latest) } else { format!("  |  ⬆ v1.{} มาแล้ว", latest) };
    }
    let Some(tag) = latest(ctx) else { return String::new() };
    if nums(&tag) <= nums(env!("CARGO_PKG_VERSION")) {
        return String::new();
    }
    let ch = crate::pick(
        &[&format!("update\tอัพเดทเป็น {} เลย", tag), &format!("skip\tข้ามไปก่อน (ใช้ {} ต่อ)", crate::VER)],
        "⬆ มีเวอร์ชันใหม่ของ ccrm",
    );
    if ch.starts_with("update") {
        relaunch_after(ctx, "beta");
    }
    if cfg!(windows) {
        format!("  |  {} มาแล้ว", tag)
    } else {
        format!("  |  ⬆ {} มาแล้ว", tag)
    }
}

/// อัปเดตเสร็จแล้วเปิด ccrm ตัวใหม่ (curl … | bash แล้ว exec ~/.local/bin/ccrm)
#[cfg(not(windows))]
fn relaunch_after(ctx: &Ctx, channel: &str) {
    use std::os::unix::process::CommandExt;
    let arg = if channel.is_empty() { String::new() } else { format!(" -s {}", channel) };
    let s = format!("curl -fsSL '{RAW}/install.sh?ts={}' | bash{}; exec \"$HOME/.local/bin/ccrm\"", ts(), arg);
    let _ = ctx;
    let e = Command::new("bash").arg("-c").arg(s).exec();
    eprintln!("เรียกตัวติดตั้งไม่ได้: {}", e);
    std::process::exit(1);
}

#[cfg(windows)]
fn relaunch_after(ctx: &Ctx, channel: &str) {
    run(ctx, channel);
    let bin = ctx.home.join("bin");
    let exe = bin.join("ccrm.exe");
    let st = if exe.exists() {
        Command::new(&exe).status()
    } else {
        Command::new("powershell").args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]).arg(bin.join("ccrm-core.ps1")).status()
    };
    std::process::exit(st.ok().and_then(|s| s.code()).unwrap_or(0));
}
