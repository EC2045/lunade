#!/bin/sh
set -e
cd "$(dirname "$0")"

# オプション:
#   NO_CARGO=1    Rustビルドをスキップし、既存の esp/EFI/BOOT/BOOTAA64.EFI を使う
#   NO_SERVE=1    ローカルサーバー起動をスキップして web/ 生成のみ行う
#   FW=...        UEFIファームウェア (QEMU_EFI.fd / edk2-aarch64-code.fd) のパスを指定
#   PORT=8000     ローカルサーバーのポート番号
#   MEM_MB=512    QEMU 仮想メモリ (MB)

echo "=== 0. 前提コマンドの確認 ==="
need_cmd() {
  if ! command -v "$1" >/dev/null 2>&1; then
    echo "エラー: '$1' が見つかりません。$2" >&2
    exit 1
  fi
}

need_cmd python3 "Python 3 をインストールしてください。"
need_cmd mformat "mtools をインストールしてください (macOS: brew install mtools / Ubuntu: sudo apt install mtools)。"
need_cmd mmd "mtools をインストールしてください。"
need_cmd mcopy "mtools をインストールしてください。"

if [ "${NO_CARGO:-0}" != "1" ]; then
  need_cmd rustup "Rust (rustup) をインストールしてください。"
  need_cmd cargo "Rust (cargo) をインストールしてください。"
fi

echo "=== 1. Lunade OS (aarch64-unknown-uefi) のビルド ==="
if [ "${NO_CARGO:-0}" = "1" ]; then
  EFI_BIN="esp/EFI/BOOT/BOOTAA64.EFI"
  if [ ! -f "$EFI_BIN" ]; then
    echo "エラー: NO_CARGO=1 ですが $EFI_BIN が見つかりません。" >&2
    exit 1
  fi
  echo "既存の $EFI_BIN を使用します。"
else
  rustup target add aarch64-unknown-uefi
  cargo build --release --target aarch64-unknown-uefi
  EFI_BIN="target/aarch64-unknown-uefi/release/lunade_os.efi"
fi

echo "=== 2. disk.img の作成と lunade.cfg / アセットのコピー ==="
rm -f ./disk.img
# macOS BSD dd と Linux GNU dd の両方で動作するようバイト数で指定 (64 MiB)
dd if=/dev/zero of=./disk.img bs=1048576 count=64
mformat -i ./disk.img -F ::

mmd -i ./disk.img ::/EFI
mmd -i ./disk.img ::/EFI/BOOT
mcopy -i ./disk.img "$EFI_BIN" ::/EFI/BOOT/BOOTAA64.EFI

for item in esp/*; do
  [ -e "$item" ] || continue
  name=$(basename "$item")
  [ "$name" = "EFI" ] && continue
  mcopy -s -i ./disk.img "$item" "::/$name"
done

echo "=== 3. Web出力ディレクトリ (web/) の準備 ==="
mkdir -p web
cp ./disk.img web/disk.img

if [ -z "${FW:-}" ]; then
  if command -v brew >/dev/null 2>&1 && [ -f "$(brew --prefix)/share/qemu/edk2-aarch64-code.fd" ]; then
    FW="$(brew --prefix)/share/qemu/edk2-aarch64-code.fd"
  elif [ -f "/opt/homebrew/share/qemu/edk2-aarch64-code.fd" ]; then
    FW="/opt/homebrew/share/qemu/edk2-aarch64-code.fd"
  elif [ -f "/usr/local/share/qemu/edk2-aarch64-code.fd" ]; then
    FW="/usr/local/share/qemu/edk2-aarch64-code.fd"
  elif [ -f "/usr/share/qemu-efi-aarch64/QEMU_EFI.fd" ]; then
    FW="/usr/share/qemu-efi-aarch64/QEMU_EFI.fd"
  elif [ -f "/usr/share/AAVMF/AAVMF_CODE.fd" ]; then
    FW="/usr/share/AAVMF/AAVMF_CODE.fd"
  else
    echo "エラー: UEFIファームウェア (edk2-aarch64-code.fd / QEMU_EFI.fd) が見つかりません。" >&2
    echo "FW=/path/to/QEMU_EFI.fd ./build_web.sh のように指定してください。" >&2
    exit 1
  fi
fi

echo "ファームウェア: $FW"
cp "$FW" web/QEMU_EFI.fd
# QEMU virt の pflash/bios 互換のため 64 MiB にパディング
python3 - << 'PY_PAD'
target = 64 * 1024 * 1024
with open("web/QEMU_EFI.fd", "r+b") as f:
    f.seek(0, 2)
    if f.tell() < target:
        f.truncate(target)
PY_PAD

echo "=== 4. QEMU Wasm のビルド（未ビルドの場合のみ実行） ==="
if [ ! -f "web/qemu-system-aarch64.js" ] || [ ! -f "web/qemu-system-aarch64.wasm" ]; then
  need_cmd git "git をインストールしてください。"

  # Build QEMU in the same Emscripten environment used by qemu-wasm.
  # Host-installed GLib/Pixman packages are not usable for a wasm32 target.
  need_cmd docker "Docker をインストールしてください (QEMU Wasm の依存ライブラリをクロスコンパイルします)。"

  if [ ! -f "qemu-wasm/Dockerfile" ]; then
    rm -rf qemu-wasm
    git clone --depth 1 https://github.com/ktock/qemu-wasm.git qemu-wasm
  fi

  # qemu-wasm pins zlib 1.3.1, but the old zlib.net URL may return an
  # HTML error page instead of the archive. Use the upstream GitHub release.
  python3 - <<'PY_ZLIB_PATCH'
from pathlib import Path

dockerfile = Path("qemu-wasm/Dockerfile")
content = dockerfile.read_text()
# These are Emscripten link settings, not C compiler options.
# Keep -DWASM_BIGINT, but move the -s settings from CFLAGS to QEMU's link flags.
for setting in (" -sWASM_BIGINT", " -sMALLOC=mimalloc", " -sASYNCIFY=1"):
    content = content.replace(setting, "")
old = "RUN curl -Ls https://zlib.net/zlib-$ZLIB_VERSION.tar.xz | tar xJC /zlib --strip-components=1"
new = "\n".join([
    "RUN curl -fL --retry 3 \\",
    "    https://github.com/madler/zlib/releases/download/v${ZLIB_VERSION}/zlib-${ZLIB_VERSION}.tar.xz \\",
    "    -o /tmp/zlib.tar.xz \\",
    "    && tar -xJf /tmp/zlib.tar.xz -C /zlib --strip-components=1 \\",
    "    && rm /tmp/zlib.tar.xz",
])

if old in content:
    content = content.replace(old, new, 1)
elif new not in content:
    raise SystemExit("エラー: qemu-wasm/Dockerfile の zlib ダウンロード行を認識できません。")
else:
    print("zlib のダウンロードURLは修正済みです。")

dockerfile.write_text(content)

# QEMU's Meson configuration must not add -no-pie to CFLAGS for Emscripten.
# Clang treats it as an unused compile argument, and -Werror makes that fatal.
meson_file = Path("qemu-wasm/meson.build")
meson_content = meson_file.read_text()
old_pie_condition = "if not get_option('b_pie')\\n  qemu_common_flags += cc.get_supported_arguments('-fno-pie', '-no-pie')"
new_pie_condition = "if not get_option('b_pie') and targetos != 'emscripten'\\n  qemu_common_flags += cc.get_supported_arguments('-fno-pie', '-no-pie')"
if old_pie_condition in meson_content:
    meson_content = meson_content.replace(old_pie_condition, new_pie_condition, 1)
elif new_pie_condition not in meson_content:
    raise SystemExit("エラー: qemu-wasm/meson.build の PIE 設定を認識できません。")
else:
    print("Emscripten向けのPIE設定は修正済みです。")
meson_file.write_text(meson_content)
PY_ZLIB_PATCH
  rm -rf qemu-wasm/build
  mkdir -p qemu-wasm/build

  # qemu-wasm's Dockerfile builds Emscripten-compatible GLib, zlib,
  # libffi, and Pixman, and pins a known-compatible Emscripten SDK.
  docker build -t lunade-qemu-wasm - < qemu-wasm/Dockerfile

  docker run --rm \
      -v "$(pwd)/qemu-wasm:/qemu" \
      -v "$(pwd)/qemu-wasm/build:/out" \
      lunade-qemu-wasm \
      sh -lc 'cd /out && emconfigure /qemu/configure \
          --target-list=aarch64-softmmu \
          --cpu=wasm32 \
          --cross-prefix= \
          --static \
          --disable-tools \
          --disable-docs \
          --enable-sdl \
          --extra-cflags="-O3 -pthread -sUSE_SDL=2" \
          --extra-ldflags="-pthread -sWASM_BIGINT -sMALLOC=mimalloc -sASYNCIFY=1 -sUSE_SDL=2 -sALLOW_MEMORY_GROWTH=1 -sINITIAL_MEMORY=512MB -sMAXIMUM_MEMORY=2GB -sPTHREAD_POOL_SIZE=4 -sEXPORTED_RUNTIME_METHODS=FS,callMain" \
          && emmake make -j"$(nproc)" qemu-system-aarch64'


  if [ -f "qemu-wasm/build/qemu-system-aarch64.js" ]; then
    cp qemu-wasm/build/qemu-system-aarch64.js web/qemu-system-aarch64.js
  elif [ -f "qemu-wasm/build/qemu-system-aarch64" ]; then
    cp qemu-wasm/build/qemu-system-aarch64 web/qemu-system-aarch64.js
  else
    echo "エラー: qemu-system-aarch64 の JS 出力が見つかりませんでした。" >&2
    exit 1
  fi

  if [ -f "qemu-wasm/build/qemu-system-aarch64.wasm" ]; then
    cp qemu-wasm/build/qemu-system-aarch64.wasm web/qemu-system-aarch64.wasm
  else
    echo "エラー: qemu-system-aarch64.wasm が見つかりませんでした。" >&2
    exit 1
  fi

  [ -f "qemu-wasm/build/qemu-system-aarch64.worker.js" ] && cp qemu-wasm/build/qemu-system-aarch64.worker.js web/
else
  echo "既存の web/qemu-system-aarch64.{js,wasm} を再利用します。"
fi

echo "=== 5. web/index.html と web/server.py の確認 ==="
if [ ! -f "web/index.html" ] || [ ! -f "web/server.py" ]; then
  echo "注意: web/index.html または web/server.py が見つかりません。"
  echo "配布された web/index.html と web/server.py を web/ に配置してください。"
  exit 1
fi

if [ "${NO_SERVE:-0}" = "1" ]; then
  echo "完了: web/ にファイル一式を出力しました。"
  exit 0
fi

echo "=== 6. ローカルサーバー起動＆ブラウザを開きます ==="
cd web
exec python3 server.py