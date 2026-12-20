#!/bin/sh
set -e
cd "$(dirname "$0")"

# 1. OSのビルド
rustup target add aarch64-unknown-uefi
cargo build --release --target aarch64-unknown-uefi

# 2. FAT32形式のEFIブートイメージ (efiboot.img) を作成 (macOS / Linux両対応)
rm -f efiboot.img
if command -v hdiutil >/dev/null 2>&1; then
  # macOS の場合: hdiutil で空の FAT32 イメージを作成 (.dmg が付くのでリネーム)
  hdiutil create -size 32m -fs MS-DOS -volname EFI -layout NONE efiboot.img
  mv efiboot.img.dmg efiboot.img
elif command -v mkfs.fat >/dev/null 2>&1; then
  # Linux の場合
  dd if=/dev/zero of=efiboot.img bs=1M count=32
  mkfs.fat -F 32 efiboot.img
fi

# 3. イメージ内に EFI/BOOT/BOOTAA64.EFI を配置
mmd -i efiboot.img ::/EFI
mmd -i efiboot.img ::/EFI/BOOT
mcopy -i efiboot.img target/aarch64-unknown-uefi/release/lunade_os.efi ::/EFI/BOOT/BOOTAA64.EFI

# 4. ISOイメージの生成
mkdir -p iso_root
cp efiboot.img iso_root/

xorriso -as mkisofs \
  -R -f -J \
  -e efiboot.img \
  -no-emul-boot \
  -o lunade_os.iso \
  iso_root

# 後片付け
rm -rf efiboot.img iso_root
echo "完了: lunade_os.iso を作成しました"