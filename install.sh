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

# beta = ตัว Rust (ccrm) + สคริปต์นี้เป็น ccrm-legacy ข้างกัน ให้ตัว Rust ส่งงานที่ยังไม่พอร์ตมาให้
channel="${1:-${CCRM_CHANNEL:-}}"
bin="$HOME/.local/bin"
mkdir -p "$bin"
script_dest="$bin/ccrm"
[[ "$channel" == beta ]] && script_dest="$bin/ccrm-legacy"
# เขียนไฟล์ชั่วคราวแล้ว mv — ไม่เขียนทับไฟล์ที่กำลังรันอยู่
tmp="$script_dest.new.$$"
if [[ -n "$script_dir" && -f "$script_dir/ccrm" ]]; then
  cp "$script_dir/ccrm" "$tmp"
else
  curl -fsSL "$raw/ccrm?ts=$(date +%s)" -o "$tmp"
fi
chmod +x "$tmp"
mv -f "$tmp" "$script_dest"

if [[ "$channel" == beta ]]; then
  case "$os/$(uname -m)" in
    Darwin/arm64) target=aarch64-apple-darwin ;;
    Darwin/x86_64) target=x86_64-apple-darwin ;;
    *) echo "ยังไม่มี ccrm beta สำหรับ $os/$(uname -m) — ใช้ ccrm update (สคริปต์) ไปก่อน"; rm -f "$bin/ccrm-legacy"; exit 1 ;;
  esac
  # prerelease beta-* ล่าสุด (API สาธารณะ ไม่ต้อง login)
  tag=$(curl -fsSL "https://api.github.com/repos/cznpsk/ccrm/releases?per_page=30" \
    | jq -r '[.[] | select(.tag_name | startswith("beta-"))][0].tag_name // empty')
  if [[ -z "$tag" ]]; then
    echo "หา release beta ไม่เจอ — ยังใช้สคริปต์เดิมต่อ"
    mv -f "$bin/ccrm-legacy" "$bin/ccrm"
    exit 1
  fi
  tmp="$bin/ccrm.new.$$"
  curl -fsSL "https://github.com/cznpsk/ccrm/releases/download/$tag/ccrm-$target" -o "$tmp"
  chmod +x "$tmp"
  if ! "$tmp" --version >/dev/null 2>&1; then
    rm -f "$tmp"
    echo "ตัว beta ที่โหลดมารันไม่ได้ — ยังใช้สคริปต์เดิมต่อ"
    mv -f "$bin/ccrm-legacy" "$bin/ccrm"
    exit 1
  fi
  mv -f "$tmp" "$bin/ccrm"
  echo "ติดตั้ง ccrm beta ($tag, $target) ไปที่ ~/.local/bin/ccrm แล้ว — กลับเป็นสคริปต์: ccrm update"
else
  rm -f "$bin/ccrm-legacy"
  echo "ติดตั้ง ccrm ไปที่ ~/.local/bin/ccrm แล้ว"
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
echo "ติดตั้งเสร็จ v$(grep -m1 '^ver=' "$script_dest" | cut -d= -f2)${tag:+ + $tag} — พิมพ์ ccrm เพื่อใช้งาน"
