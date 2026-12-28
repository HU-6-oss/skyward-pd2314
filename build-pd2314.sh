#!/bin/bash
# 构建 iQOO Z8（PD2314）的 Skyward 镜像。
#
# 这台机器没有 recovery 分区：原厂 recovery 的 ramdisk 在 vendor_boot 里，
# 所以产物是"改过 ramdisk 的 vendor_boot 整分区镜像"，刷 vendor_boot 而不是 recovery。
#
# 依赖：Rust（见 rust-toolchain.toml）、Android NDK r29（ANDROID_NDK_HOME）、cargo-ndk、
#       Python 3 + zstandard（pip install zstandard）、lz4 命令行工具。
#
# 用法：
#   ANDROID_NDK_HOME=/path/to/ndk STOCK_VENDOR_BOOT=/path/to/vendor_boot.img ./build-pd2314.sh
# STOCK_VENDOR_BOOT 是原厂 vendor_boot.img（从对应版本的 vivo 全量包/线刷包里取）。
set -euo pipefail

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
OUT="$ROOT/out"

: "${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME to Android NDK r29}"
: "${STOCK_VENDOR_BOOT:?set STOCK_VENDOR_BOOT to the stock vendor_boot.img}"
[ -f "$STOCK_VENDOR_BOOT" ] || { echo "no stock vendor_boot at $STOCK_VENDOR_BOOT" >&2; exit 1; }

cd "$ROOT"

echo "== android: skyward"
cargo ndk -t arm64-v8a --platform 30 build --locked --release -p skyward

echo "== android: skyward-system-init (static)"
RUSTFLAGS="-C target-feature=+crt-static" \
  cargo ndk -t arm64-v8a --platform 30 build --locked --release \
  -p skyward-system-init --target-dir target/system-init

echo "== pack"
mkdir -p "$OUT"
python tools/pd2314/pack_pd2314.py --stock "$STOCK_VENDOR_BOOT" --usb --out "$OUT/pd2314-stage.img"
python tools/pd2314/strip_probe.py "$OUT/pd2314-stage.img" "$OUT/skyward-pd2314.img"
rm -f "$OUT/pd2314-stage.img"

ls -lh "$OUT/skyward-pd2314.img"
sha256sum "$OUT/skyward-pd2314.img"
