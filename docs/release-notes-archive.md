# Release notes archive

สำเนาบันทึก release ทุกตัวของ cznpsk/ccrm ก่อนล้าง release เก่า (13 ธ.ค. 2026) — ข้อความดิบตามที่อยู่บน GitHub เรียงจากใหม่ไปเก่า · git tag ยังอยู่ครบ

## v1.62 — 2026-12-02

build 62 — Ctrl-E: แชทที่ทำงานแค่ใน ~ ย้ายเฉพาะไฟล์ที่แชทสร้าง/แก้เข้าวอลต์ได้ (โฟลเดอร์ = ย้ายทั้งโฟลเดอร์, ไฟล์เดี่ยว = <วอลต์>/home-files + ลิงก์กลับ)

## rel-v62 (prerelease) — 2026-12-02
_rel-v62 (Rust beta)_

ccrm ตัว Rust (beta) — ติดตั้ง: ccrm update beta · กลับเป็นสคริปต์: ccrm update

## beta-1.62 (prerelease) — 2026-12-02
_beta-1.62 (Rust beta)_

ccrm ตัว Rust (beta) — ติดตั้ง: ccrm update beta · กลับเป็นสคริปต์: ccrm update

## v1.61 — 2026-12-02

build 61: ตัวติดตั้ง Windows ไม่โชว์แถบ progress (เคยทำบรรทัดภาษาไทยแรกเพี้ยนใน Windows Terminal) · ลบ ccrm.exe.old ที่ค้างจากการอัปเดตให้เอง

## rel-v61 (prerelease) — 2026-12-02
_rel-v61 (Rust beta)_

ccrm ตัว Rust (beta) — ติดตั้ง: ccrm update beta · กลับเป็นสคริปต์: ccrm update

## v1.60 — 2026-12-02

ccrm v1.60 (build 60) — ตัว Rust บน Windows: lock-setup / lock-reset เป็น Rust (ทดสอบบนเครื่อง Windows ARM จริงแล้ว)
- รูปแบบเวอร์ชันใหม่: แสดง v1.<build> (ไฟล์ VERSION ยังเป็นเลข build 60 — ตัวเก่าอัปเดตได้ตามปกติ)
- แก้ installer Windows: โหลดตัว Rust แล้วรันตรวจไม่ได้ (ไฟล์ .exe.new) ทำให้ตกไปใช้สคริปต์
- task ล็อกอัตโนมัติแยกตามผู้ใช้ (ccrm-sleeplock-<user>) — เครื่องที่มีหลายผู้ใช้ไม่ทับ task กันแล้ว
- lock-setup: โปรแกรม PowerShell ลูกไม่ค้างเมื่อ stdin เป็น pipe, ไม่เตือนซ้อนระหว่างย้ายข้อมูล

## rel-v60 (prerelease) — 2026-12-02
_rel-v60 (Rust beta)_

ccrm ตัว Rust (beta) — ติดตั้ง: ccrm update beta · กลับเป็นสคริปต์: ccrm update

## beta-0.6.1 (prerelease) — 2026-12-02
_beta-0.6.1 (Rust beta)_

ccrm ตัว Rust (beta) — ติดตั้ง: ccrm update beta · กลับเป็นสคริปต์: ccrm update

## beta-0.6.0 (prerelease) — 2026-12-02
_beta-0.6.0 (Rust beta)_

ccrm ตัว Rust (beta) — ติดตั้ง: ccrm update beta · กลับเป็นสคริปต์: ccrm update

## v59 — 2026-12-02

แก้: แถวแชทที่เริ่มที่ ~ แล้วค่อยทำงานในโปรเจกต์ ค้างเป็น ~ ตลอด (ไม่มี 📁) — cache โฟลเดอร์แชทใหม่ (cwd4) จำขนาดไฟล์แชทไว้ แถวที่เป็น ~ หรือไม่มีโฟลเดอร์จะคิดใหม่เมื่อแชทโตขึ้น (Rust + bash + PowerShell รูปแบบเดียวกัน, ย้ายจาก cwd3 ให้อัตโนมัติ) · แนบ 4 binary + สคริปต์

## rel-v59 (prerelease) — 2026-12-02
_rel-v59 (Rust beta)_

ccrm ตัว Rust (beta) — ติดตั้ง: ccrm update beta · กลับเป็นสคริปต์: ccrm update

## v58 — 2026-12-02

ตัวหลักเป็น Rust ครบ (จาก beta-0.5.0): lock/unlock/status, lock-auto + ตัวเฝ้าพับจอ, update, Ctrl-E ย้ายโปรเจกต์/project-out, lock-projects, lock-cleanup, lock-setup/lock-reset (Mac) — Windows lock-setup/reset ยังใช้สคริปต์ · แนบ 4 binary + สคริปต์ (ถอยกลับได้ด้วย ccrm update script)

## rel-v58 (prerelease) — 2026-12-02
_rel-v58 (Rust beta)_

ccrm ตัว Rust (beta) — ติดตั้ง: ccrm update beta · กลับเป็นสคริปต์: ccrm update

## beta-0.5.0 (prerelease) — 2026-12-02
_beta-0.5.0 (Rust beta)_

ccrm ตัว Rust (beta) — ติดตั้ง: ccrm update beta · กลับเป็นสคริปต์: ccrm update

## beta-0.4.0 (prerelease) — 2026-12-02
_beta-0.4.0 (Rust beta)_

ccrm ตัว Rust (beta) — ติดตั้ง: ccrm update beta · กลับเป็นสคริปต์: ccrm update

## v57 — 2026-12-02

ccrm ตัว Rust เป็นตัวหลักแล้ว (โค้ดเดียวกับ beta-0.2.0 ที่ทดสอบบน Windows ผ่าน): รายการแชท/เปิดแชท/ล็อก/ปลดล็อกเป็น Rust ส่วนอื่นส่งต่อสคริปต์ที่ติดตั้งข้างกัน · อัปเดต: ccrm update · ถอยกลับเป็นสคริปต์: ccrm update script

## beta-0.3.0 (prerelease) — 2026-12-02
_beta-0.3.0 (Rust beta)_

ccrm ตัว Rust (beta) — ติดตั้ง: ccrm update beta · กลับเป็นสคริปต์: ccrm update

## rel-v57 (prerelease) — 2026-12-02
_rel-v57 (Rust beta)_

ccrm ตัว Rust (beta) — ติดตั้ง: ccrm update beta · กลับเป็นสคริปต์: ccrm update

## beta-0.2.0 (prerelease) — 2026-12-02
_beta-0.2.0 (Rust beta)_

ccrm ตัว Rust (beta) — ติดตั้ง: ccrm update beta · กลับเป็นสคริปต์: ccrm update

## beta-0.1.0 (prerelease) — 2026-12-02
_beta-0.1.0 (Rust beta)_

ccrm ตัว Rust (beta) — ติดตั้ง: ccrm update beta · กลับเป็นสคริปต์: ccrm update

## v56 — 2026-12-02

v56: ช่อง Rust beta — ccrm update beta ลงตัว Rust (เร็วกว่า, งานล็อก/วอลต์ยังใช้สคริปต์เดิม) · ccrm update กลับเป็นสคริปต์

## v55 — 2026-12-02

ccrm lock-projects: ติ๊กเลือกโฟลเดอร์โปรเจกต์ (ที่แชททุกตัวใช้ + path ที่ใส่เพิ่ม) ย้ายเข้าวอลต์ทีเดียว · Mac + Windows

## v54 — 2026-12-02

Windows: Codex เปิดแล้วเด้ง → ซ่อม daemon / เปิดแบบ --no-daemon อัตโนมัติ และค้างข้อความ error ไว้

## v53 — 2026-12-02

Windows: lock-setup ลบ ~\.codex\app-server-* (ไฟล์ .sock copy ไม่ได้) ก่อนย้ายเข้าวอลต์

## v52 — 2026-11-25

Windows: กัน Codex daemon release ผสมเก่า/ใหม่ตอนรวมเข้าวอลต์

## v51 — 2026-11-25

Windows: lock-setup ข้ามปัญหา Access denied ของ ~\.codex\.sandbox (ย้ายไว้นอกวอลต์ + junction)

## v50 — 2026-11-25

Windows: lock-setup บอกสาเหตุเมื่อรวมเข้าวอลต์ไม่สำเร็จ (ที่ว่าง/ไฟล์ถูกเปิด)

## v49 — 2026-11-25

Windows: แก้ error Split-Path ตอนเปิด ccrm; lock-setup รวม ~\.codex ที่ค้างนอกวอลต์เข้าวอลต์ได้

## v48 — 2026-11-25

Windows: 🔒 icon per row resolves junctions; lock-status shows where each AI's chats live; unlock warns if a vendor folder is outside the vault

## v47 — 2026-11-25

Windows: fix raw escape codes (←[36m ◙) in Ctrl-E popup and lock message, including inside Windows Terminal

## v46 — 2026-11-25

Windows conhost (PowerShell ธรรมดา): แก้ Ctrl-E/ข้อความขึ้นโค้ดดิบ ←[36m ◙ — เปิด VT เอง ถ้าเปิดไม่ได้ใช้แบบไม่มีสี; ไอคอน ■ ♦ แทนอีโมจินอก Windows Terminal (CCRM_EMOJI=1 บังคับอีโมจิ)

## v45 — 2026-11-19

- ลิงก์โฟลเดอร์โปรเจกต์ที่ย้ายเข้าวอลต์ (Ctrl-E): ตอนล็อกซ่อนจาก Finder/Explorer, ตอนปลดล็อกแสดงกลับมาเปิดได้ตามปกติ (Mac: chflags -h hidden · Windows: attrib +h +s /L)

## v44 — 2026-11-19

- Ctrl-N = เปิด Claude ใหม่ (claude --dangerously-skip-permissions)
- Ctrl-X = เปิด Codex ใหม่ (codex --yolo)
เปิดในโฟลเดอร์ที่สั่ง ccrm · แสดงคีย์ที่หัวรายการ

## v43 — 2026-11-02

- ล้างประวัติคำสั่งที่พิมพ์ทุกครั้งที่ล็อก (Mac: zsh/bash/~/.zsh_sessions/REPL + ปิด SHELL_SESSION_HISTORY · Windows: PowerShell/pwsh/VS Code, Git Bash, REPL)
- Mac: ล็อกหน้าจอแล้ววอลต์ล็อกตาม (AI ยังรัน = รอ เหมือนพับจอ)
- Mac: IslandAgent ขวางการล็อกชั่วคราว — ลองซ้ำ 5 วิ
- Mac: สั่งล็อกเองแล้วมีโปรแกรมอื่นถือไฟล์ (ssh ฯลฯ) — บอกว่าใครเปิดอะไร แล้วถามปิดให้

## v42 — 2026-10-28

- Windows: เมนู "ตั้งค่าเลย" / "อัพเดท" เลือกแล้วไม่ทำงาน (PowerShell อ่านภาษาไทยจาก fzf เพี้ยน) — แก้แล้ว, เมนูอัปเดตบน Windows ขึ้นได้แล้ว
- Windows: Ctrl-E ย้ายโฟลเดอร์โปรเจกต์เข้า/ออกวอลต์ (เท่ากับ Mac) + 📂 แสดงโฟลเดอร์ของแถวที่เลือก
- Mac: Ctrl-E ย้ายคืนได้กับโฟลเดอร์ที่จดในทะเบียน (เช่นย้ายไป ws-projects)

## v41 — 2026-10-28

- รายการ: 🔒 = แชทอยู่ในวอลต์, 📁 = โฟลเดอร์โปรเจกต์อยู่ในวอลต์ · บรรทัด 📂 บอกโฟลเดอร์ของแถวที่เลือก (ใช้โฟลเดอร์ที่แชทใช้บ่อยสุด)
- ชื่อแชทยาวได้ 200 ตัว คอลัมน์ชิด ซ่อนช่องพรีวิวด้านขวา
- Mac: Ctrl-E ย้ายโฟลเดอร์โปรเจกต์เข้า/ออกวอลต์ — popup เลือกจากทุกโฟลเดอร์ที่แชทใช้ (4 · 4,5 · 4-5 · a) ตรวจโฟลเดอร์ใหญ่/ระบบ, โปรแกรมที่เปิดอยู่, ที่ว่าง · ที่เดิมเป็นลิงก์ path ใช้ต่อได้ · lock-status แสดงโปรเจกต์ในวอลต์
- Windows: ไอคอน/ชื่อเต็ม/ซ่อนพรีวิว (Ctrl-E ยังไม่มี)

## v40 — 2026-10-28

ซ่อนช่องพรีวิวข้อความแชทด้านขวา — รายการ session ใช้เต็มความกว้างจอ ชื่อแชทไม่ถูกตัด

## v39 — 2026-10-28

รายการ session: แสดง 🔒 หน้าแถวที่โฟลเดอร์โปรเจกต์ (cwd) อยู่ในวอลต์เข้ารหัส — แถวที่โปรเจกต์อยู่ข้างนอกไม่มีไอคอน

## v38 — 2026-10-28

Windows: codex 'socket directory is not private' ครอบคลุมทุกโฟลเดอร์ ~\.codex\app-server-* (daemon, control ฯลฯ) — ตอนเปิด ccrm ถ้าไม่มี codex เปิดอยู่จะลบโฟลเดอร์ที่สิทธิ์ผิดให้ codex สร้างใหม่เอง (มีแต่ socket/lock/log ไม่มีแชท)

## v37 — 2026-10-28

Windows: codex 'socket directory is not private to the current user' — ตั้งสิทธิ์โฟลเดอร์ ~\.codex\app-server-daemon ให้ตรงตามที่ codex ตรวจ (เจ้าของ = ผู้ใช้, สิทธิ์ผู้ใช้คนเดียว, ไม่สืบทอด) อัตโนมัติตอนเปิด ccrm

## v36 — 2026-10-28

Windows: แก้ v35 — ตั้งสิทธิ์ไฟล์ในวอลต์ผิดจนอ่านไม่ได้ (ชื่อ session ขึ้น (ว่าง), codex Access is denied) ตอนนี้ตั้งสิทธิ์ที่ตัวโฟลเดอร์แล้วให้ไฟล์ข้างในสืบทอด และซ่อมไฟล์ที่เสียให้อัตโนมัติครั้งเดียวตอนเปิด ccrm

## v35 — 2026-10-28

Windows: codex resume ขึ้น 'socket directory is not private to the current user' — ไดรฟ์ VeraCrypt ให้ Users เข้าถึง แก้ ACL โฟลเดอร์ในวอลต์ให้เหลือ ตัวเรา+SYSTEM+Administrators (เหมือนใน profile) อัตโนมัติตอนเปิด ccrm/ปลดล็อก

## v34 — 2026-10-28

ccrm lock-reset: ลืมรหัสผ่าน — เปลี่ยนชื่อวอลต์เดิมเก็บไว้ (ไม่ลบ นึกรหัสออกยังเปิดได้) ถอดลิงก์ แล้วตั้งวอลต์+รหัสใหม่ทันที ต้องพิมพ์ รีเซ็ต/reset ยืนยัน

## v33 — 2026-10-28

หัวรายการแยก 2 บรรทัด: บรรทัดแรก = จำนวน session · เวอร์ชัน · 🔓 Ctrl-L=ล็อก · แจ้งอัปเดต / บรรทัดสอง = ปุ่มลัดอื่น — ไม่ตกขอบเมื่อพรีวิวกินครึ่งจอ

## v32 — 2026-10-28

Windows lock-setup: ดาวน์โหลด VeraCrypt จาก GitHub ก่อน (เร็วกว่า Launchpad ~5 เท่า) ถ้าไม่มีไฟล์ (เช่น 1.26.30 = 404) หรือช้าค้าง ลอง Launchpad และรุ่น 1.26.29 ต่อ · แสดงแถบความคืบหน้า ไม่ค้างเงียบ

## v31 — 2026-10-28

Mac: ล็อกอัตโนมัติตอนพับจอแม้เครื่องไม่ sleep (Owly/caffeinate) — ถ้า AI ยังรันอยู่จะรอให้ปิดเองก่อน · Windows: ccrm update / ติดตั้งด้วย irm|iex ภาษาไทยไม่เพี้ยนแล้ว · แสดง ccrm vXX ที่หัวรายการ

## v30 — 2026-10-28

lock-setup: เจอ Claude/Codex/Kimi/Gemini เปิดอยู่ — แสดง PID แล้วถามว่าให้ปิดให้เลยไหม (พิมพ์ y) ไม่ต้องไปปิดเอง

## v29 — 2026-10-28

Windows: ล็อกอัตโนมัติทุกครั้งที่เปิดเครื่อง/เข้าสู่ระบบ (Fast Startup ทำให้วอลต์ค้าง mount) — เครื่องที่ตั้งไว้แล้วเติมให้เองตอนเปิด ccrm · ทุกเครื่อง: เช็คเวอร์ชันใหม่ทันทีตอนเปิด ccrm และถามอัปเดตก่อนใช้งาน

## v28 — 2026-10-28

Mac: ปลดล็อกแล้วเจอไฟล์ที่ถูกเขียนลง ~/.claude ตอนล็อก — แสดงรายการและเสนอย้ายไป ~/.ccrm-stray-<เวลา> แล้วปลดล็อกต่อ (ไม่ลบ) · ตอนล็อกเตือนถ้ามีไฟล์ถูกเขียนเข้ามา

## v27 — 2026-10-28

รายการ session แสดงครบทุกที่เก็บ: ที่ปกติ + ที่ตั้งผ่าน CLAUDE_CONFIG_DIR / CODEX_HOME · resume เปิดด้วยที่เก็บของ session นั้นอัตโนมัติ

## v26 — 2026-10-28

Windows: อ่าน/เขียนรายการที่เก็บนอกที่ปกติผ่าน System.IO.File (เลี่ยง Get-Content -Encoding ที่พังบางเครื่อง) · ทดสอบการย้าย CLAUDE_CONFIG_DIR/CODEX_HOME บน Windows VM ผ่านครบ

## v25 — 2026-10-28

ย้ายที่เก็บที่ตั้งผ่าน CLAUDE_CONFIG_DIR/CODEX_HOME นอกที่ปกติเข้าวอลต์ด้วย (symlink/junction ที่เดิม) · Windows ไม่ทับ CLAUDE_CONFIG_DIR เดิม · lock-cleanup แสดง/ลบสำรองครบ (หมายเหตุ: การย้ายบน Windows ยังไม่ได้ทดสอบบนเครื่องจริง)

## v24 — 2026-10-26

setup ภาษาไทยทั้งหมด + แสดงรายการ session เดิมที่จะย้ายเข้าวอลต์ให้อัตโนมัติ · Windows ติดตั้ง VeraCrypt แบบเงียบ

## v23 — 2026-10-24

Windows: ccrm lock-setup เข้ารหัส session Claude/Codex/Kimi/Gemini ด้วย VeraCrypt (ติดตั้งให้เอง รองรับ ARM64) + claude-lock/claude-unlock + ล็อกอัตโนมัติตอน sleep · macOS: แก้ Ctrl-L

## v22 — 2026-10-24

macOS: แก้ Ctrl-L ล็อกจากหน้า ccrm + เช็คที่ว่างในวอลต์เดิมก่อนย้ายข้อมูลเข้า

## v21 — 2026-10-24

macOS: ccrm lock-setup เข้ารหัส session Claude/Codex/Kimi/Gemini (AES-256) + claude-lock/claude-unlock + ล็อกอัตโนมัติตอน sleep

## v20 — 2026-09-01
_ccrm v20_

- ทุกการดาวน์โหลด/เช็คเวอร์ชันดึงจาก release asset — อัพเดทได้ทันทีไม่ติดแคช raw 5 นาที
- (v19) แก้ถามอัพเดทวนซ้ำ + เมนูอัพเดทเป็น fzf เลื่อนขึ้นลง

## v19 — 2026-09-01
_ccrm v19_

- แก้ถามอัพเดทวนซ้ำ (เทียบเวอร์ชันเป็นตัวเลข)
- เมนูอัพเดทเป็น fzf เลื่อนขึ้นลง + Enter (Esc = ข้าม) แทน Y/n

## v18 — 2026-09-01
_ccrm v18_

## ติดตั้ง / อัพเดท

**macOS / Linux / WSL**
```bash
curl -fsSL https://raw.githubusercontent.com/cznpsk/ccrm/main/install.sh | bash
```
**Windows (PowerShell)**
```powershell
irm https://raw.githubusercontent.com/cznpsk/ccrm/main/install.ps1 | iex
```
ติดตั้งแล้วใช้ `ccrm update` ได้เลย

## ของใหม่ตั้งแต่ v9
- Windows: Tab สองทีลบ session เหมือน macOS, Enter = resume ตรง
- แสดงชื่อที่ /rename ของ Claude และ Codex ถูกต้อง (customTitle / session_index thread_name)
- เปิดเร็วขึ้นมาก: label cache + สแกนเฉพาะส่วนที่งอกของไฟล์ + stream เข้า fzf ทันที
- แสดงทุกโปรเจกต์เป็นค่าเริ่มต้น, Ctrl-A = รีเฟรช
- Kimi resume: cd เข้าโปรเจกต์เดิมให้ถูก (ฟิลด์ cwd)
- self-update: `ccrm update` + เช็คเวอร์ชันจาก GitHub ตอนเปิด และถามอัพเดทให้ทันทีถ้ามีเวอร์ชันใหม่
- Windows: เลิกใช้ Get-Content -Encoding ที่พังบนบางเครื่อง

