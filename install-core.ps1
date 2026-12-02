# ติดตั้ง ccrm สำหรับ Windows PowerShell — install.ps1 (ASCII) โหลดไฟล์นี้มารันด้วย -File
# (irm | iex ใน PS 5.1 อ่านเป็น Latin-1 ทำภาษาไทย/BOM เพี้ยน)
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$ErrorActionPreference = 'Stop'
# ปิดแถบ progress ของ Invoke-WebRequest — ไฟล์นี้รันด้วย -File (powershell ใหม่ ไม่ได้ค่าจาก install.ps1)
# แถบ progress ของ PS 5.1 จำ/คืนช่องจอใต้ตัวมันด้วย CHAR_INFO (ช่องละ 1 ตัวอักษร UTF-16) — Windows Terminal
# เก็บสระ/วรรณยุกต์ไทยรวมเป็นกลุ่มในช่องเดียว พอคืนช่องกลายเป็น � (บรรทัดไทยที่อยู่ใต้แถบเพี้ยน)
$ProgressPreference = 'SilentlyContinue'

$raw = 'https://github.com/cznpsk/ccrm/releases/latest/download'
$dir = if ($MyInvocation.MyCommand.Path) { Split-Path -Parent $MyInvocation.MyCommand.Path } else { $null }
$binDir = Join-Path $HOME 'bin'
New-Item -ItemType Directory -Force -Path $binDir | Out-Null

if (-not (Get-Command fzf -ErrorAction SilentlyContinue)) {
  Write-Host 'ติดตั้ง fzf ...'
  if (Get-Command winget -ErrorAction SilentlyContinue) {
    winget install -e --id junegunn.fzf
  } else {
    Write-Host 'ไม่มี winget ในเครื่องนี้ ติดตั้ง fzf เองจาก https://github.com/junegunn/fzf/releases แล้วรัน install.ps1 ใหม่'
    exit 1
  }
}

Remove-Item (Join-Path $binDir 'ccrm.ps1') -ErrorAction SilentlyContinue
foreach ($f in 'ccrm-core.ps1', 'ccrm.cmd') {
  $dest = Join-Path $binDir $f
  if ($dir -and (Test-Path (Join-Path $dir $f))) {
    Copy-Item (Join-Path $dir $f) $dest -Force
  } else {
    $ts = [DateTimeOffset]::Now.ToUnixTimeSeconds()
    Invoke-WebRequest -UseBasicParsing -Uri "$raw/$f`?ts=$ts" -OutFile $dest
  }
}
Write-Host "ติดตั้ง ccrm ไปที่ $binDir แล้ว"

# ccrm.exe (ตัว Rust beta) มาก่อน ccrm.cmd ตาม PATHEXT — beta = วาง exe, ปกติ = เอา exe ออก
# exe ที่กำลังรันลบ/เขียนทับไม่ได้แต่เปลี่ยนชื่อได้ — ย้ายเป็น .old ไว้ แล้วลบรอบหน้า
$exe = Join-Path $binDir 'ccrm.exe'
Get-ChildItem -LiteralPath $binDir -Filter 'ccrm.exe.old*' -ErrorAction SilentlyContinue | ForEach-Object { Remove-Item -LiteralPath $_.FullName -Force -ErrorAction SilentlyContinue }
function Move-ExeAway {
  if (Test-Path -LiteralPath $exe) {
    $old = $exe + '.old'
    if (Test-Path -LiteralPath $old) { $old = $exe + '.old' + [DateTime]::Now.Ticks }
    Move-Item -LiteralPath $exe -Destination $old -Force
  }
}
# ปกติ (v57+) = ccrm.exe ตัว Rust จาก releases/latest · beta = จาก prerelease beta-* ล่าสุด
# script = สคริปต์อย่างเดียว (ถอยกลับ) · โหลด/รัน exe ไม่ได้ = ใช้สคริปต์เหมือนเดิม (ccrm.cmd + ccrm-core.ps1 วางไว้เสมอ)
$betaTag = $null
$rustNote = ''
$channel = $env:CCRM_CHANNEL
$arch = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
$target = if ($arch -eq 'ARM64') { 'aarch64-pc-windows-msvc' } else { 'x86_64-pc-windows-msvc' }
$exeUrl = $null
if ($channel -eq 'script') {
  $exeUrl = $null
} elseif ($channel -eq 'beta') {
  try {
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    $rels = Invoke-RestMethod -UseBasicParsing -Uri 'https://api.github.com/repos/cznpsk/ccrm/releases?per_page=30' -Headers @{ 'User-Agent' = 'ccrm-installer' }
    $betaTag = @($rels | Where-Object { $_.tag_name -like 'beta-*' } | Select-Object -First 1).tag_name
  } catch { $betaTag = $null }
  if ($betaTag) { $exeUrl = "https://github.com/cznpsk/ccrm/releases/download/$betaTag/ccrm-$target.exe" }
  else { Write-Host 'หา release beta ไม่เจอ — ใช้แบบสคริปต์' }
} else {
  $exeUrl = "$raw/ccrm-$target.exe?ts=$([DateTimeOffset]::Now.ToUnixTimeSeconds())"
}
$exeOk = $false
if ($exeUrl) {
  # ต้องลงท้าย .exe — PowerShell รันไฟล์ .exe.new ไม่ได้ ("operation not supported") ทำให้ตก fallback สคริปต์ทุกเครื่อง (v57-v59)
  $new = Join-Path $binDir 'ccrm.new.exe'
  try {
    Invoke-WebRequest -UseBasicParsing -Uri $exeUrl -OutFile $new -ErrorAction Stop
    $v = & $new --version 2>$null
    if ($LASTEXITCODE -eq 0 -and "$v" -like 'ccrm *') { $exeOk = $true }
  } catch { $exeOk = $false }
  if ($exeOk) {
    Move-ExeAway
    Move-Item -LiteralPath $new -Destination $exe -Force
    if ($channel -eq 'beta') { Write-Host "ติดตั้ง ccrm beta ($betaTag, $target) แล้ว — กลับเป็นตัวปกติ: ccrm update" }
    else { $rustNote = ' (Rust)'; Write-Host "ติดตั้ง ccrm ตัว Rust ($target) แล้ว — ถอยกลับเป็นสคริปต์: ccrm update script" }
  } else {
    Remove-Item -LiteralPath $new -Force -ErrorAction SilentlyContinue
    $betaTag = $null
    Write-Host 'โหลด/รันตัว Rust ไม่ได้ — ใช้แบบสคริปต์ไปก่อน'
  }
}
if (-not $exeOk) {
  Move-ExeAway
}
if (-not $exeOk) {
  # ไม่มี ccrm.exe แล้ว (update script / โหลด exe ไม่ได้) แต่ task ยังเรียก ccrm.exe — ตั้งใหม่ในแบบสคริปต์
  # task แยกตาม user (ccrm-sleeplock-<user>) · ชื่อเดิมดูเฉพาะที่เป็นของ user นี้ — ของ user อื่นห้ามแตะ
  $t = Get-ScheduledTask -TaskPath '\' -TaskName ('ccrm-sleeplock-' + $env:USERNAME) -ErrorAction SilentlyContinue
  if (-not $t) {
    $t = Get-ScheduledTask -TaskPath '\' -TaskName 'ccrm-sleeplock' -ErrorAction SilentlyContinue
    if ($t -and (("$($t.Principal.UserId)" -split '\\')[-1] -ine $env:USERNAME)) { $t = $null }
  }
  $rk = (Get-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name 'ccrm-sleeplock' -ErrorAction SilentlyContinue).'ccrm-sleeplock'
  $ta = if ($t) { (@($t.Actions | ForEach-Object { $_.Arguments }) -join ' ') } else { '' }
  if ($ta -like '*ccrm.exe*' -or $rk -like '*ccrm.exe*') {
    & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $binDir 'ccrm-core.ps1') lock-auto | Out-Null
  }
}

try {
  $policy = Get-ExecutionPolicy -Scope CurrentUser
  if ($policy -eq 'Restricted' -or $policy -eq 'AllSigned' -or $policy -eq 'Undefined') {
    Set-ExecutionPolicy -Scope CurrentUser -ExecutionPolicy RemoteSigned -Force
    Write-Host 'ตั้ง ExecutionPolicy เป็น RemoteSigned (CurrentUser) แล้ว'
  }
} catch {
  Write-Host 'ตั้ง ExecutionPolicy ไม่ได้ (เครื่องนี้อาจล็อกด้วย Group Policy) — ไม่เป็นไร ccrm.cmd ใช้ -ExecutionPolicy Bypass เฉพาะตัวอยู่แล้ว'
}

$userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
if ($userPath -notlike "*$binDir*") {
  [Environment]::SetEnvironmentVariable('Path', "$userPath;$binDir", 'User')
  Write-Host "เพิ่ม $binDir เข้า PATH แล้ว (ต้องเปิด terminal ใหม่ถึงจะเห็นผล)"
}

foreach ($c in 'claude', 'codex') {
  if (-not (Get-Command $c -ErrorAction SilentlyContinue)) {
    Write-Host "หมายเหตุ: ยังไม่มี $c CLI ในเครื่องนี้ — ต้องติดตั้งแยกเองก่อนใช้ ccrm resume $c session"
  }
}

if (-not (Test-Path (Join-Path $env:LOCALAPPDATA 'ccrm\vault.hc'))) {
  Write-Host ''
  Write-Host 'ใหม่: เข้ารหัส session ทุกค่ายด้วยรหัสผ่าน + ล็อกอัตโนมัติตอน sleep — พิมพ์ ccrm lock-setup'
}

$verLine = Select-String -LiteralPath (Join-Path $binDir 'ccrm-core.ps1') -Pattern '^\$ver = (\d+)' | Select-Object -First 1
$installedVer = if ($verLine) { $verLine.Matches[0].Groups[1].Value } else { '?' }
Write-Host ''
$betaNote = if ($betaTag -and (Test-Path -LiteralPath $exe)) { " + $betaTag" } else { $rustNote }
Write-Host "ติดตั้งเสร็จ v1.$installedVer$betaNote — เปิด terminal ใหม่แล้วพิมพ์ ccrm"
