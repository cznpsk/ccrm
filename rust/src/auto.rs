// phase 3: ล็อกอัตโนมัติ — พอร์ตจากสคริปต์เดิมตรงตัว
//   mac: _lid_watch / _lid_hook / _sleep_hook (lock-auto) + เติมตัวเฝ้าพับจอตอนเปิด ccrm
//   Windows: Set-SleepTask (task ccrm-sleeplock) + Test-LogonLock ตอนเปิด ccrm
// ตัว beta ชี้ task/plist ไปที่ไบนารีที่ติดตั้งไว้ (~/.local/bin/ccrm, ~\bin\ccrm.exe) ไม่ใช่ current_exe

#[cfg(not(windows))]
pub use mac::{ai_pids, lid_watch, lock_auto, startup};
#[cfg(windows)]
pub use win::{lock_auto, set_sleep_task, startup, task_exists};

#[cfg(not(windows))]
mod mac {
    use crate::ctx::{p2s, Ctx};
    use crate::vault;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::thread::sleep;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    const PATH_ENV: &str = "/usr/bin:/bin:/usr/sbin:/sbin:/opt/homebrew/bin:/usr/local/bin";

    fn lid_plist(ctx: &Ctx) -> PathBuf {
        ctx.home.join("Library/LaunchAgents/com.cznpsk.ccrm-lidlock.plist")
    }

    fn sleep_plist(ctx: &Ctx) -> PathBuf {
        ctx.home.join("Library/LaunchAgents/com.cznpsk.ccrm-sleeplock.plist")
    }

    /// ไบนารีที่ติดตั้งไว้ — plist ต้องชี้ที่นี่ (ไม่ใช่ current_exe ที่อาจเป็นไฟล์ชั่วคราว)
    fn installed(ctx: &Ctx) -> String {
        p2s(&ctx.home.join(".local/bin/ccrm"))
    }

    /// launchctl bootout/bootstrap — CCRM_TEST_NO_LAUNCHCTL = ไม่แตะ launchd จริง (ทดสอบด้วย HOME ปลอม)
    fn launchctl(a: &str, pl: &Path) {
        if std::env::var_os("CCRM_TEST_NO_LAUNCHCTL").is_some() {
            return;
        }
        let dom = format!("gui/{}", unsafe { libc::getuid() });
        let _ = Command::new("launchctl").arg(a).arg(&dom).arg(pl).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }

    fn xml_esc(s: &str) -> String {
        s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
    }

    // ---------------- _lid_hook ----------------
    /// ไม่มี /bin/bash นำหน้า — ไบนารีรันตรงได้ และสคริปต์เดิมก็รันได้ผ่าน shebang (กลับไปใช้สคริปต์ก็ไม่พัง)
    fn lid_hook(ctx: &Ctx, on: bool) {
        let pl = lid_plist(ctx);
        launchctl("bootout", &pl);
        let _ = fs::remove_file(&pl);
        if !on {
            return;
        }
        if let Some(d) = pl.parent() {
            let _ = fs::create_dir_all(d);
        }
        let body = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>com.cznpsk.ccrm-lidlock</string>
  <key>ProgramArguments</key>
  <array>
    <string>{me}</string>
    <string>lid-watch</string>
  </array>
  <key>EnvironmentVariables</key>
  <dict><key>PATH</key><string>{PATH_ENV}</string></dict>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
</dict>
</plist>
"#,
            me = xml_esc(&installed(ctx))
        );
        let _ = fs::write(&pl, body);
        launchctl("bootstrap", &pl);
        println!("  ✓ ล็อกอัตโนมัติตอนพับจอ/ล็อกหน้าจอ (ถ้ายังมี AI รันอยู่ จะรอให้มันปิดเองก่อนค่อยล็อก)");
    }

    fn find_sleepwatcher() -> Option<PathBuf> {
        if let Some(p) = crate::which("sleepwatcher") {
            return Some(p);
        }
        ["/opt/homebrew/sbin/sleepwatcher", "/usr/local/sbin/sleepwatcher"].iter().map(PathBuf::from).find(|p| p.exists())
    }

    // ---------------- _sleep_hook (ccrm lock-auto [off]) ----------------
    pub fn lock_auto(ctx: &Ctx, on: bool) -> i32 {
        let pl = sleep_plist(ctx);
        if !on {
            launchctl("bootout", &pl);
            let _ = fs::remove_file(&pl);
            lid_hook(ctx, false);
            println!("ปิดล็อกอัตโนมัติ (sleep / พับจอ) แล้ว");
            return 0;
        }
        lid_hook(ctx, true);
        let mut sw = find_sleepwatcher();
        if sw.is_none() {
            if crate::which("brew").is_some() {
                println!("ติดตั้ง sleepwatcher ...");
                let _ = crate::cmd("brew").args(["install", "sleepwatcher"]).stdout(Stdio::null()).stderr(Stdio::null()).status();
                sw = ["/opt/homebrew/sbin/sleepwatcher", "/usr/local/sbin/sleepwatcher"].iter().map(PathBuf::from).find(|p| p.exists());
            }
            if sw.is_none() {
                println!("  ! ติดตั้ง sleepwatcher ไม่ได้ (ต้องมี Homebrew) — ข้ามล็อกอัตโนมัติ");
                return 1;
            }
        }
        let sw = p2s(&sw.unwrap());
        if let Some(d) = pl.parent() {
            let _ = fs::create_dir_all(d);
        }
        let body = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>com.cznpsk.ccrm-sleeplock</string>
  <key>ProgramArguments</key>
  <array>
    <string>{sw}</string>
    <string>-V</string>
    <string>-s</string>
    <string>'{me}' lock --auto</string>
  </array>
  <key>EnvironmentVariables</key>
  <dict><key>PATH</key><string>{PATH_ENV}</string></dict>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
</dict>
</plist>
"#,
            sw = xml_esc(&sw),
            me = xml_esc(&installed(ctx))
        );
        let _ = fs::write(&pl, body);
        launchctl("bootout", &pl);
        launchctl("bootstrap", &pl);
        println!("  ✓ ล็อกอัตโนมัติตอนเครื่อง sleep (ปิดฝา) — AI CLI ที่เปิดค้างจะถูกปิดให้ก่อนล็อก");
        0
    }

    /// ตอนเปิด ccrm: ตั้งล็อกอัตโนมัติไว้ก่อน v31 (มีแค่ตอน sleep) — เติมตัวเฝ้าพับจอให้เอง
    pub fn startup(ctx: &Ctx) {
        if sleep_plist(ctx).is_file() && !lid_plist(ctx).is_file() {
            lid_hook(ctx, true);
        }
    }

    // ---------------- _lid_watch ----------------
    fn out(cmd: &str, args: &[&str]) -> String {
        Command::new(cmd).args(args).stderr(Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
    }

    /// ทดสอบ (debug เท่านั้น): CCRM_TEST_LID_FILE มีคำว่า closed / locked = ฝาพับ / จอล็อก
    fn test_state() -> Option<String> {
        #[cfg(debug_assertions)]
        if let Some(f) = std::env::var_os("CCRM_TEST_LID_FILE") {
            return Some(fs::read_to_string(f).unwrap_or_default());
        }
        None
    }

    fn lid_closed() -> bool {
        if let Some(s) = test_state() {
            return s.contains("closed");
        }
        out("ioreg", &["-r", "-k", "AppleClamshellState", "-d", "1"]).contains("\"AppleClamshellState\" = Yes")
    }

    // หน้าจอล็อก (Ctrl-Cmd-Q, hot corner, จอดับแล้วต้องใส่รหัส) — macOS ใส่ key นี้ใน IOConsoleUsers ตอนล็อกเท่านั้น
    fn screen_locked() -> bool {
        if let Some(s) = test_state() {
            return s.contains("locked");
        }
        out("ioreg", &["-n", "Root", "-d1"]).contains("\"CGSSessionScreenIsLocked\"=Yes")
    }

    /// CLI ที่เปิดอยู่ทั้งเครื่อง (_ai_running) — pgrep ชื่อตรง + บรรทัดคำสั่ง, ไม่นับตัวเอง, เรียงแบบ sort -u
    /// ทดสอบ (debug): CCRM_TEST_AI_FILE = ไฟล์รายการ pid (ไม่มีไฟล์ = ไม่มี AI)
    pub fn ai_pids() -> Vec<String> {
        #[cfg(debug_assertions)]
        if let Some(f) = std::env::var_os("CCRM_TEST_AI_FILE") {
            let mut v: Vec<String> = fs::read_to_string(&f).unwrap_or_default().split_whitespace().map(str::to_string).collect();
            if v.is_empty() && Path::new(&f).exists() {
                v.push("999999".into());
            }
            return v;
        }
        let me = std::process::id().to_string();
        let mut s = String::new();
        for n in ["claude", "codex", "kimi", "gemini"] {
            s.push_str(&out("pgrep", &["-x", n]));
        }
        s.push_str(&out("pgrep", &["-f", "(^|/)(codex|gemini|kimi)( |$)"]));
        let mut v: Vec<String> = s.lines().map(str::trim).filter(|l| !l.is_empty() && *l != me).map(str::to_string).collect();
        v.sort();
        v.dedup();
        v
    }

    fn ai_running() -> bool {
        !ai_pids().is_empty()
    }

    fn now() -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
    }

    fn test_num(_k: &str) -> Option<u64> {
        #[cfg(debug_assertions)]
        {
            std::env::var(_k).ok().and_then(|s| s.parse().ok())
        }
        #[cfg(not(debug_assertions))]
        None
    }

    /// _vault_lock 1 >/dev/null 2>&1 — รันเป็น process ลูกของตัวเอง (lock --auto) ปิด output
    fn lock_auto_once(ctx: &Ctx) -> bool {
        #[cfg(debug_assertions)]
        if let Ok(f) = std::env::var("CCRM_TEST_LOCK_LOG") {
            use std::io::Write;
            if let Ok(mut w) = fs::OpenOptions::new().create(true).append(true).open(&f) {
                let _ = writeln!(w, "lock {}", now());
            }
            return std::env::var("CCRM_TEST_LOCK_RC").as_deref() == Ok("0");
        }
        let _ = ctx;
        Command::new(std::env::current_exe().unwrap_or_else(|_| PathBuf::from("ccrm")))
            .args(["lock", "--auto"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    /// พับจอแต่เครื่องไม่ sleep (Owly/caffeinate/ต่อจอนอก) sleepwatcher ไม่ทำงาน — เฝ้าฝาจอเองทุก 3 วิ
    /// AI ยังรันอยู่ = ยังไม่ล็อก รอให้ปิดไปเองก่อน · ลองไม่เกิน 3 ครั้งต่อการพับหนึ่งครั้ง (เว้น 30 วิ)
    pub fn lid_watch(ctx: &Ctx) -> i32 {
        let _ = std::env::set_current_dir("/");
        let tick = Duration::from_millis(test_num("CCRM_TEST_TICK_MS").unwrap_or(3000));
        let gap = test_num("CCRM_TEST_GAP_S").unwrap_or(30);
        let iters = test_num("CCRM_TEST_ITERS");
        let (mut tries, mut next) = (0u32, 0u64);
        let mut i = 0u64;
        loop {
            sleep(tick);
            if let Some(n) = iters {
                i += 1;
                if i > n {
                    return 0;
                }
            }
            // พับจอ หรือ ล็อกหน้าจอ — กฎเดียวกัน (AI ยังรัน = รอ)
            if !lid_closed() && !screen_locked() {
                tries = 0;
                next = 0;
                continue;
            }
            // ล้างประวัติทันทีที่พับจอ/ล็อกหน้าจอ แม้วอลต์ยังรอ AI อยู่
            if tries == 0 && next == 0 {
                vault::clear_history(ctx);
                next = 1;
            }
            if !ctx.vault_mounted() {
                continue;
            }
            if ai_running() {
                continue;
            }
            let t = now();
            if !(tries < 3 && t >= next) {
                continue;
            }
            tries += 1;
            next = t + gap;
            if lock_auto_once(ctx) {
                tries = 3;
            }
        }
    }
}

#[cfg(windows)]
mod win {
    use crate::ctx::Ctx;
    use crate::vault::run_ps;
    use std::process::{Command, Stdio};

    // Set-SleepTask ของ ccrm-core.ps1 ทุกบรรทัด — ต่างแค่ Command/Arguments ($form = exe → เรียก ccrm.exe lock -Auto)
    // powershell -WindowStyle Hidden ครอบไว้เหมือนเดิม: exe เป็น console app ถ้า task เรียกตรงจะมีหน้าต่างดำโผล่ทุกครั้ง
    const SLEEP_PS: &str = r#"
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
# task แยกตาม user — ชื่อเดิม ccrm-sleeplock ใช้ร่วมทั้งเครื่อง ลบได้เฉพาะถ้าเป็นของ user นี้
$taskName = 'ccrm-sleeplock-' + $env:USERNAME
$legacyTask = 'ccrm-sleeplock'
$runName = 'ccrm-sleeplock'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
function Say([string]$t) { if (-not $quiet) { Write-Host $t } }
Unregister-ScheduledTask -TaskPath '\' -TaskName $taskName -Confirm:$false -ErrorAction SilentlyContinue
$lt = Get-ScheduledTask -TaskPath '\' -TaskName $legacyTask -ErrorAction SilentlyContinue
if ($lt) {
  $u = "$($lt.Principal.UserId)"; $me = [System.Security.Principal.WindowsIdentity]::GetCurrent()
  if ($u -ieq $me.Name -or $u -ieq $me.User.Value -or ($u -split '\\')[-1] -ieq $env:USERNAME) {
    Unregister-ScheduledTask -TaskPath '\' -TaskName $legacyTask -Confirm:$false -ErrorAction SilentlyContinue
  }
}
Remove-ItemProperty -Path $runKey -Name $runName -ErrorAction SilentlyContinue
if (-not $on) { Say 'ปิดล็อกอัตโนมัติแล้ว'; return }
$core = Join-Path $HOME 'bin\ccrm-core.ps1'
$exe = Join-Path $HOME 'bin\ccrm.exe'
$user = [System.Security.Principal.WindowsIdentity]::GetCurrent().Name
$q = "&lt;QueryList&gt;&lt;Query Id='0' Path='System'&gt;&lt;Select Path='System'&gt;*[System[Provider[@Name='Microsoft-Windows-Kernel-Power'] and (EventID=42 or EventID=506)]]&lt;/Select&gt;&lt;/Query&gt;&lt;/QueryList&gt;"
if ($form -eq 'exe') {
  $taskArgs = "-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -Command `"& '$exe' lock -Auto`""
} else {
  $taskArgs = "-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File `"$core`" lock -Auto"
}
$xArgs = [System.Security.SecurityElement]::Escape($taskArgs)
$logon = "<LogonTrigger><Enabled>true</Enabled><UserId>$user</UserId></LogonTrigger>"
foreach ($withLogon in $true, $false) {
$trig = if ($withLogon) { $logon } else { '' }
$xml = @"
<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers><EventTrigger><Enabled>true</Enabled><Subscription>$q</Subscription></EventTrigger>$trig</Triggers>
  <Principals><Principal id="Author"><UserId>$user</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT2M</ExecutionTimeLimit>
    <Enabled>true</Enabled>
  </Settings>
  <Actions Context="Author"><Exec><Command>powershell.exe</Command><Arguments>$xArgs</Arguments></Exec></Actions>
</Task>
"@
try {
  Register-ScheduledTask -TaskName $taskName -Xml $xml -ErrorAction Stop | Out-Null
} catch {
  if ($withLogon) { continue }
  Say "  ! ตั้งล็อกอัตโนมัติไม่ได้: $($_.Exception.Message)"; exit 1
}
# ไม่มีสิทธิ์ตั้ง logon trigger — ใช้ Run key ของผู้ใช้แทน (ไม่ต้อง admin)
if (-not $withLogon) { Set-ItemProperty -Path $runKey -Name $runName -Value "powershell.exe $taskArgs" }
break
}
Say '  ✓ ล็อกอัตโนมัติตอนเครื่อง sleep และทุกครั้งที่เปิดเครื่อง/เข้าสู่ระบบ — AI CLI ที่เปิดค้างจะถูกปิดให้ก่อนล็อก'
"#;

    /// exe = task เรียก ccrm.exe (ตัว beta) · script = task เรียก ccrm-core.ps1 (กลับไปใช้สคริปต์)
    pub fn set_sleep_task(on: bool, exe: bool, quiet: bool) -> i32 {
        let head = format!(
            "$on = ${}\n$form = '{}'\n$quiet = ${}\n",
            if on { "true" } else { "false" },
            if exe { "exe" } else { "script" },
            if quiet { "true" } else { "false" }
        );
        run_ps(&(head + SLEEP_PS), false)
    }

    pub fn lock_auto(on: bool) -> i32 {
        set_sleep_task(on, true, false);
        // สคริปต์เดิม exit 0 เสมอ
        0
    }

    fn text(b: &[u8]) -> String {
        // schtasks /xml ส่งออกเป็น UTF-16 (บางเครื่อง) หรือ code page — เอาแค่ส่วน ASCII ไว้หาคำ
        if b.len() >= 2 && b.iter().skip(1).step_by(2).take(64).filter(|&&x| x == 0).count() > 16 {
            let u: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            String::from_utf16_lossy(&u)
        } else {
            String::from_utf8_lossy(b).into_owned()
        }
    }

    fn query_xml(name: &str) -> Option<String> {
        let o = Command::new("schtasks").args(["/query", "/tn", name, "/xml"]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
        if !o.status.success() {
            return None;
        }
        Some(text(&o.stdout))
    }

    fn user() -> String {
        std::env::var("USERNAME").unwrap_or_default()
    }

    /// task ชื่อเดิมเป็นของ user นี้ไหม — ดูทุก <UserId> (Principal/LogonTrigger) ตัดโดเมนแล้วเทียบชื่อ
    fn owned(xml: &str) -> bool {
        let me = user().to_lowercase();
        if me.is_empty() {
            return false;
        }
        let x = xml.to_lowercase();
        let mut rest = x.as_str();
        while let Some(i) = rest.find("<userid>") {
            let r = &rest[i + 8..];
            let Some(j) = r.find("</userid>") else { break };
            let id = r[..j].trim();
            if id.rsplit('\\').next().unwrap_or(id) == me {
                return true;
            }
            rest = &r[j..];
        }
        false
    }

    /// (xml, ชื่อใหม่แล้วหรือยัง) — ชื่อ ccrm-sleeplock-<user> ก่อน, ไม่มีค่อยดูชื่อเดิมที่เป็นของ user นี้
    fn task_xml() -> Option<(String, bool)> {
        if let Some(x) = query_xml(&format!("\\ccrm-sleeplock-{}", user())) {
            return Some((x, true));
        }
        query_xml("\\ccrm-sleeplock").filter(|x| owned(x)).map(|x| (x, false))
    }

    pub fn task_exists() -> bool {
        task_xml().is_some()
    }

    fn run_key() -> Option<String> {
        let o = Command::new("reg")
            .args(["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "ccrm-sleeplock"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        if !o.status.success() {
            return None;
        }
        Some(text(&o.stdout))
    }

    /// ตอนเปิด ccrm (Test-LogonLock): ไม่มี task = ผู้ใช้ปิดเอง ไม่ต้องเติม
    /// มี task แต่ไม่มี logon trigger/Run key (ตั้งก่อน v29) หรือยังเรียกสคริปต์อยู่ → ตั้งใหม่ให้เรียก ccrm.exe
    pub fn startup(_ctx: &Ctx) {
        let Some((x, named)) = task_xml() else { return };
        let x = x.to_lowercase();
        let rk = run_key().map(|s| s.to_lowercase());
        let logon = x.contains("logontrigger") || rk.is_some();
        let exe_form = x.contains("ccrm.exe") && rk.as_deref().map(|r| r.contains("ccrm.exe")).unwrap_or(true);
        if !logon || !exe_form || !named {
            // ตั้งก่อน v29 = บอกผู้ใช้เหมือนสคริปต์ · แค่ย้ายจากสคริปต์มา exe = เงียบ
            set_sleep_task(true, true, logon);
        }
    }
}
