// ที่อยู่ไฟล์ / วอลต์ / ไอคอน — ต้องตรงกับสคริปต์เดิม (ccrm, ccrm-core.ps1) ทุกตัว เพราะใช้ไฟล์ร่วมกัน
use std::env;
use std::path::{Path, PathBuf};

pub struct Icons {
    pub lock: String,
    pub unlock: String,
    pub dir: String,
    pub open: String,
    pub emoji: bool,
}

pub struct Ctx {
    pub home: PathBuf,
    pub claude_roots: Vec<PathBuf>,
    pub codex_roots: Vec<PathBuf>,
    pub exe: PathBuf,
    pub ic: Icons,
    #[cfg(windows)]
    pub lad: PathBuf,
}

fn home_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(p) = env::var_os("USERPROFILE") {
            return PathBuf::from(p);
        }
    }
    PathBuf::from(env::var_os("HOME").unwrap_or_default())
}

/// เทียบ path แบบที่สคริปต์แต่ละฝั่งทำ: mac = ตรงตัว, Windows = ไม่สนตัวพิมพ์
pub fn same_path(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase()
    } else {
        a == b
    }
}

pub fn starts_with_ci(s: &str, pre: &str) -> bool {
    if cfg!(windows) {
        s.to_lowercase().starts_with(&pre.to_lowercase())
    } else {
        s.starts_with(pre)
    }
}

pub fn p2s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

impl Ctx {
    pub fn new() -> Ctx {
        let home = home_dir();
        let exe = env::current_exe().unwrap_or_else(|_| PathBuf::from("ccrm"));
        let mut c = Ctx {
            claude_roots: vec![home.join(".claude")],
            codex_roots: vec![home.join(".codex")],
            home,
            exe,
            ic: Icons { lock: String::new(), unlock: String::new(), dir: String::new(), open: String::new(), emoji: true },
            #[cfg(windows)]
            lad: PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_default()),
        };
        if let Some(r) = c.env_root("CLAUDE_CONFIG_DIR", ".claude") {
            c.claude_roots.push(r);
        }
        if let Some(r) = c.env_root("CODEX_HOME", ".codex") {
            c.codex_roots.push(r);
        }
        c.ic = icons();
        c
    }

    /// ที่เก็บที่ตั้งผ่านตัวแปร (ถ้าไม่ใช่ที่ปกติ) — _env_root / Get-Roots
    fn env_root(&self, var: &str, def: &str) -> Option<PathBuf> {
        let v = env::var(var).ok().filter(|s| !s.is_empty())?;
        let d = p2s(&self.home.join(def));
        #[cfg(windows)]
        {
            let v = v.trim_end_matches(['\\', '/']).to_string();
            if v.is_empty() || same_path(&v, &d) {
                return None;
            }
            Some(PathBuf::from(v))
        }
        #[cfg(not(windows))]
        {
            let mut p = v;
            if let Some(rest) = p.strip_prefix("~/") {
                p = format!("{}/{}", p2s(&self.home), rest);
            }
            while p.ends_with('/') && p != "/" {
                p.pop();
            }
            if p == d {
                None
            } else {
                Some(PathBuf::from(p))
            }
        }
    }

    pub fn exe_dir(&self) -> PathBuf {
        self.exe.parent().map(Path::to_path_buf).unwrap_or_default()
    }

    /// สคริปต์เดิมที่ติดตั้งข้าง binary — งานที่ยังไม่พอร์ตส่งให้ตัวนี้ทำ
    pub fn legacy(&self) -> PathBuf {
        if cfg!(windows) {
            self.exe_dir().join("ccrm-core.ps1")
        } else {
            self.exe_dir().join("ccrm-legacy")
        }
    }

    pub fn home_s(&self) -> String {
        p2s(&self.home)
    }

    /// path → แสดงแบบ ~ (${cw/#$HOME/~} / Show-P)
    pub fn show_p(&self, p: &str) -> String {
        let h = self.home_s();
        if !h.is_empty() && starts_with_ci(p, &h) {
            format!("~{}", &p[h.len()..])
        } else {
            p.to_string()
        }
    }

    // ---------------- วอลต์ ----------------
    #[cfg(not(windows))]
    pub fn vault_mp(&self) -> PathBuf {
        self.home.join(".claude")
    }

    #[cfg(not(windows))]
    pub fn vault_configured(&self) -> bool {
        self.home.join("Library/Application Support/.ws.sparsebundle").is_dir()
    }

    #[cfg(not(windows))]
    pub fn vault_mounted(&self) -> bool {
        #[cfg(debug_assertions)]
        if env::var("CCRM_TEST_MOUNTED").as_deref() == Ok("1") {
            return true;
        }
        let needle = format!(" on {} (", p2s(&self.vault_mp()));
        std::process::Command::new("mount")
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).contains(&needle))
            .unwrap_or(false)
    }

    /// วอลต์เปิดอยู่ (ใช้ตัดสินไอคอน/ที่เก็บ cache)
    #[cfg(not(windows))]
    pub fn vault_on(&self) -> bool {
        self.vault_configured() && self.vault_mounted()
    }

    #[cfg(windows)]
    pub fn vault_file(&self) -> PathBuf {
        self.lad.join("ccrm").join("vault.hc")
    }

    #[cfg(windows)]
    pub fn vault_configured(&self) -> bool {
        self.vault_file().exists()
    }

    /// ไดรฟ์ที่ mount วอลต์อยู่ — ดูจาก junction ~\.claude (Get-VaultLetter)
    #[cfg(windows)]
    pub fn vault_letter(&self) -> Option<char> {
        let j = self.home.join(".claude");
        let md = std::fs::symlink_metadata(&j).ok()?;
        if !md.file_type().is_symlink() {
            return None;
        }
        let t = strip_verbatim(&p2s(&std::fs::read_link(&j).ok()?));
        let mut ch = t.chars();
        let l = ch.next()?.to_ascii_uppercase();
        if !l.is_ascii_uppercase() || ch.next()? != ':' || ch.next()? != '\\' {
            return None;
        }
        if Path::new(&format!("{}:\\claude", l)).exists() {
            Some(l)
        } else {
            None
        }
    }

    // ---------------- cache ----------------
    pub fn label_cache(&self) -> PathBuf {
        #[cfg(windows)]
        {
            if self.vault_file().exists() {
                let d = self.home.join(".claude").join(".ccrm");
                let _ = std::fs::create_dir_all(&d);
                return d.join("labels2.tsv");
            }
            self.lad.join("ccrm-labels2.tsv")
        }
        #[cfg(not(windows))]
        {
            let outside = self.home.join(".cache").join("ccrm-labels2.tsv");
            let p = if self.vault_configured() {
                let inside = self.vault_mp().join(".ccrm").join("labels2.tsv");
                // cache เดิมข้างนอก — ย้ายเข้าวอลต์
                if !inside.is_file() && outside.is_file() {
                    let _ = std::fs::create_dir_all(inside.parent().unwrap());
                    let _ = std::fs::rename(&outside, &inside);
                }
                inside
            } else {
                outside
            };
            touch(&p);
            p
        }
    }

    pub fn cwd_cache(&self, vault_on: bool) -> PathBuf {
        #[cfg(windows)]
        let p = if vault_on {
            self.home.join(".claude").join(".ccrm").join("cwd3.tsv")
        } else {
            self.lad.join("ccrm-cwd3.tsv")
        };
        #[cfg(not(windows))]
        let p = if vault_on {
            self.vault_mp().join(".ccrm").join("cwd3.tsv")
        } else {
            self.home.join(".cache").join("ccrm-cwd3.tsv")
        };
        touch(&p);
        p
    }

    pub fn nag_off_file(&self) -> PathBuf {
        #[cfg(windows)]
        {
            self.lad.join("ccrm-lock-nag-off")
        }
        #[cfg(not(windows))]
        {
            self.home.join(".cache").join("ccrm-lock-nag-off")
        }
    }
}

fn touch(p: &Path) {
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::OpenOptions::new().create(true).append(true).open(p);
}

/// \\?\V:\x / \??\V:\x → V:\x
pub fn strip_verbatim(s: &str) -> String {
    for pre in [r"\\?\UNC\", r"\\?\", r"\??\"] {
        if let Some(r) = s.strip_prefix(pre) {
            if pre.ends_with(r"UNC\") {
                return format!(r"\\{}", r);
            }
            return r.to_string();
        }
    }
    s.to_string()
}

/// อีโมจิ: Windows Terminal / VS Code วาดได้ · conhost วาดไม่ได้ — ใช้สัญลักษณ์กว้าง 1 ช่อง + เว้นวรรค
fn icons() -> Icons {
    let emoji = match env::var("CCRM_EMOJI").as_deref() {
        Ok("1") => true,
        Ok("0") => false,
        _ => {
            if cfg!(windows) {
                env::var_os("WT_SESSION").is_some() || env::var("TERM_PROGRAM").as_deref() == Ok("vscode")
            } else {
                true
            }
        }
    };
    if emoji {
        Icons { lock: "🔒".into(), unlock: "🔓".into(), dir: "📁".into(), open: "📂".into(), emoji }
    } else {
        Icons { lock: "\u{25A0} ".into(), unlock: "\u{25A1} ".into(), dir: "\u{2666} ".into(), open: "\u{25BA}".into(), emoji }
    }
}
