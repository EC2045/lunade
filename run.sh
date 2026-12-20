#!/bin/sh
# Lunade OS をビルドして QEMU (aarch64 + UEFI) で起動する
#   FW=...   ファームウェアのパスを指定
#   GPU=...  画面デバイスを指定 (例: GPU=ramfb で最大1024x768)
#   RES=...  解像度 (例: RES=1280x800, 3840x2160)。UI は解像度に応じて自動で拡大される
set -e
cd "$(dirname "$0")"

# ファームウェア: 未指定なら Homebrew → Linux の順で探す
if [ -z "$FW" ]; then
  if command -v brew >/dev/null 2>&1; then
    FW="$(brew --prefix)/share/qemu/edk2-aarch64-code.fd"
  else
    FW=/usr/share/qemu-efi-aarch64/QEMU_EFI.fd
  fi
fi

# 画面: virtio-gpu なら好きな解像度にできる (ramfb は 1024x768 まで)
RES="${RES:-2560x1440}"
GPU="${GPU:-virtio-gpu-pci,xres=${RES%x*},yres=${RES#*x}}"

rustup target add aarch64-unknown-uefi
cargo build --release --target aarch64-unknown-uefi

mkdir -p esp/EFI/BOOT
cp target/aarch64-unknown-uefi/release/lunade_os.efi esp/EFI/BOOT/BOOTAA64.EFI

FS_FLAG=""
if [ "${FULLSCREEN:-0}" = "1" ]; then
  FS_FLAG="-full-screen"
fi

# Cocoa selects the first pointer type; keep only the absolute tablet so it
# does not fall back to relative-mouse capture semantics.
qemu-system-aarch64 \
  -M virt -cpu cortex-a72 -m 1G \
  -bios "$FW" \
  -drive format=raw,file=fat:rw:esp \
  -netdev user,id=net0 \
  -device virtio-net-pci,netdev=net0 \
  -device "$GPU" -device qemu-xhci -device usb-kbd -device usb-tablet \
  $FS_FLAG \
  -serial stdio
