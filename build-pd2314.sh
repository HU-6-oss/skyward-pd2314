#!/bin/bash
# 构建 iQOO Z8（PD2314）的 Skyward 镜像。
#
# 这台机器没有 recovery 分区：原厂 recovery 的 ramdisk 在 vendor_boot 里，
# 所以本脚本产出的是"改过 ramdisk 的 vendor_boot 整分区镜像"，刷 vendor_boot 而不是 recovery。
#
# 用法：
#   STOCK_VENDOR_BOOT=/path/to/vendor_boot.img ./build-pd2314.sh
# 默认从桌面那份线刷包里取原厂 vendor_boot.img。
set -euo pipefail

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
DEVICE=pd2314
CONFIG="$ROOT/devices/$DEVICE.toml"
STOCK="${STOCK_VENDOR_BOOT:-/c/Users/Administrator/Desktop/PD2314_A_14.1.16.0.W10.V000L1_vivo_osc_mtk_alps-release-u0.bsp-pre4_system/PD2314_A_14.1.16.0.W10.V000L1_vivo_osc_mtk_alps-release-u0.bsp-pre4_system/vendor_boot.img}"
OUT="$ROOT/out"

: "${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME to Android NDK r29}"
[ -f "$CONFIG" ] || { echo "no device config at $CONFIG" >&2; exit 1; }
[ -f "$STOCK" ] || { echo "no stock vendor_boot at $STOCK" >&2; exit 1; }

cd "$ROOT"

echo "== host: skyward-pack"
cargo build --locked --release -p skyward-pack

echo "== android: skyward"
cargo ndk -t arm64-v8a --platform 30 build --locked --release -p skyward

echo "== android: skyward-system-init (static)"
RUSTFLAGS="-C target-feature=+crt-static" \
  cargo ndk -t arm64-v8a --platform 30 build --locked --release \
  -p skyward-system-init --target-dir target/system-init

echo "== pack"
mkdir -p "$OUT"
target/release/skyward-pack recovery \
  --stock "$STOCK" \
  --binary target/aarch64-linux-android/release/skyward \
  --system-init target/system-init/aarch64-linux-android/release/system-init \
  --config "$CONFIG" \
  --font resources/fonts/MiSansVF.ttf \
  --mono resources/fonts/KirkMono-Regular.ttf \
  --mono-license resources/fonts/KirkMono-OFL.txt \
  --out "$OUT/skyward-$DEVICE.img"

ls -lh "$OUT/skyward-$DEVICE.img"
sha256sum "$OUT/skyward-$DEVICE.img"
