#!/usr/bin/env bash
# ติดตั้ง ccrm — รองรับ macOS และ Linux/WSL
set -euo pipefail

os="$(uname)"
raw="https://github.com/cznpsk/ccrm/releases/latest/download"
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]:-/nonexistent}")" 2>/dev/null && pwd || true)"

install_dep() {
  local cmd="$1" pkg="$2"
  command -v "$cmd" >/dev/null 2>&1 && return 0
  echo "ติดตั้ง $cmd ..."
  if [[ "$os" == "Darwin" ]]; then
    if ! command -v brew >/dev/null 2>&1; then
      echo "ต้องมี Homebrew ก่อน: https://brew.sh"
      exit 1
    fi
    brew install "$pkg"
  else
    sudo apt-get update -y
    sudo apt-get install -y "$pkg"
  fi
}

install_dep fzf fzf
install_dep jq jq

# ปกติ (v57+) = ตัว Rust จาก releases/latest · beta = ตัว Rust จาก prerelease beta-* ล่าสุด
# script = สคริปต์อย่างเดียว (ถอยกลับ) — ตัว Rust ใช้สคริปต์นี้เป็น ccrm-legacy ข้างกัน ส่งงานที่ยังไม่พอร์ตให้
# โหลด/รันตัว Rust ไม่ได้ หรือเครื่องไม่รองรับ = ติดตั้งแบบสคริปต์เหมือนเดิม
channel="${1:-${CCRM_CHANNEL:-}}"
bin="$HOME/.local/bin"
mkdir -p "$bin"
# เขียนไฟล์ชั่วคราวแล้ว mv — ไม่เขียนทับไฟล์ที่กำลังรันอยู่
tmp="$bin/ccrm-legacy.new.$$"
if [[ -n "$script_dir" && -f "$script_dir/ccrm" ]]; then
  cp "$script_dir/ccrm" "$tmp"
else
  curl -fsSL "$raw/ccrm?ts=$(date +%s)" -o "$tmp"
fi
chmod +x "$tmp"
mv -f "$tmp" "$bin/ccrm-legacy"
script_dest="$bin/ccrm-legacy"

# สคริปต์อย่างเดียว — ccrm-legacy กลายเป็น ccrm
_as_script() {
  mv -f "$bin/ccrm-legacy" "$bin/ccrm"
  script_dest="$bin/ccrm"
  [[ -n "${1:-}" ]] && echo "$1"
  echo "ติดตั้ง ccrm (สคริปต์) ไปที่ ~/.local/bin/ccrm แล้ว"
}

target=""
case "$os/$(uname -m)" in
  Darwin/arm64) target=aarch64-apple-darwin ;;
  Darwin/x86_64) target=x86_64-apple-darwin ;;
esac

tag=""
if [[ "$channel" == script ]]; then
  _as_script
elif [[ -z "$target" ]]; then
  _as_script "ยังไม่มี ccrm ตัว Rust สำหรับ $os/$(uname -m) — ใช้แบบสคริปต์"
else
  url="$raw/ccrm-$target"
  if [[ "$channel" == beta ]]; then
    # prerelease beta-* ล่าสุด (API สาธารณะ ไม่ต้อง login)
    tag=$(curl -fsSL "https://api.github.com/repos/cznpsk/ccrm/releases?per_page=30" \
      | jq -r '[.[] | select(.tag_name | startswith("beta-"))][0].tag_name // empty')
    url="https://github.com/cznpsk/ccrm/releases/download/$tag/ccrm-$target"
  fi
  tmp="$bin/ccrm.new.$$"
  if [[ "$channel" == beta && -z "$tag" ]]; then
    _as_script "หา release beta ไม่เจอ — ใช้แบบสคริปต์"
  elif ! curl -fsSL "$url?ts=$(date +%s)" -o "$tmp" 2>/dev/null; then
    rm -f "$tmp"; tag=""
    _as_script "โหลดตัว Rust ไม่ได้ — ใช้แบบสคริปต์ไปก่อน"
  else
    chmod +x "$tmp"
    if ! "$tmp" --version >/dev/null 2>&1; then
      rm -f "$tmp"; tag=""
      _as_script "ตัว Rust ที่โหลดมารันไม่ได้ — ใช้แบบสคริปต์ไปก่อน"
    else
      mv -f "$tmp" "$bin/ccrm"
      if [[ "$channel" == beta ]]; then
        echo "ติดตั้ง ccrm beta ($tag, $target) ไปที่ ~/.local/bin/ccrm แล้ว — กลับเป็นตัวปกติ: ccrm update"
      else
        tag="Rust"
        echo "ติดตั้ง ccrm ($target) ไปที่ ~/.local/bin/ccrm แล้ว — ถอยกลับเป็นสคริปต์: ccrm update script"
      fi
    fi
  fi
fi

case ":$PATH:" in
  *":$HOME/.local/bin:"*) ;;
  *)
    echo ""
    echo "หมายเหตุ: ~/.local/bin ยังไม่อยู่ใน PATH เพิ่มบรรทัดนี้ใน ~/.bashrc หรือ ~/.zshrc:"
    echo '  export PATH="$HOME/.local/bin:$PATH"'
    echo "แล้วเปิด terminal ใหม่"
    ;;
esac

echo ""
for c in claude codex; do
  if ! command -v "$c" >/dev/null 2>&1; then
    echo "หมายเหตุ: ยังไม่มี $c CLI ในเครื่องนี้ — ต้องติดตั้งแยกเองก่อนใช้ ccrm resume $c session"
  fi
done

if [[ "$os" == "Darwin" && ! -d "$HOME/Library/Application Support/.ws.sparsebundle" ]]; then
  echo ""
  echo "ใหม่: เข้ารหัส session ทุกค่ายด้วยรหัสผ่าน + ล็อกอัตโนมัติตอน sleep — พิมพ์ ccrm lock-setup"
fi

echo ""
echo "ติดตั้งเสร็จ v1.$(grep -m1 '^ver=' "$script_dest" | cut -d= -f2)${tag:+ + $tag} — พิมพ์ ccrm เพื่อใช้งาน"
