#!/usr/bin/env python3
"""Pack a Skyward vendor_boot image for iQOO Z8 (PD2314).

Does what `skyward-pack recovery` does, for the phone's vendor_boot instead
of a recovery partition: the stock recovery ramdisk keeps its init, adbd,
SELinux policy and libraries; `system/bin/recovery` becomes Skyward, which
the commands other recoveries' scripts look for link to.

Everything but the stock image has a default taken from the repository, so
the usual run is:

    cargo ndk -t arm64-v8a --platform 30 build --release -p skyward
    python tools/pd2314/pack_pd2314.py --stock vendor_boot_stock.img --out out/stage.img
    python tools/pd2314/strip_probe.py out/stage.img out/skyward-pd2314.img

`--compress zstd` is what the bootloader takes; lz4 builds a ramdisk past
what it will load.
"""
import argparse
import hashlib
import os
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
ASSETS = os.path.join(HERE, "assets")
import ramdisk as rd_mod  # noqa: E402
import vendor_boot as vb_mod  # noqa: E402

# What the repository already holds, so a bare run needs no paths.
DEFAULT_BINARY = os.path.join(REPO, "target", "aarch64-linux-android", "release", "skyward")
DEFAULT_SYSTEM_INIT = os.path.join(REPO, "target", "system-init", "aarch64-linux-android", "release", "system-init")
DEFAULT_CONFIG = os.path.join(REPO, "devices", "pd2314.toml")
DEFAULT_FONT = os.path.join(REPO, "resources", "fonts", "MiSansVF.ttf")
DEFAULT_MONO = os.path.join(REPO, "resources", "fonts", "KirkMono-Regular.ttf")
DEFAULT_MONO_LICENSE = os.path.join(REPO, "resources", "fonts", "KirkMono-OFL.txt")
DEFAULT_MTP_RC = os.path.join(REPO, "crates", "skyward-pack", "src", "mtp.rc")
DEFAULT_TASK_PROFILES = os.path.join(REPO, "crates", "skyward-pack", "src", "task_profiles.json")

RECOVERY = "system/bin/recovery"
COMMANDS = ["system/bin/7za", "system/bin/avbctl", "system/bin/resetprop", "system/bin/unzip", "system/bin/zstd"]
SYSTEM_INIT = "skyward/system-init"
CONFIG = "skyward/device.toml"
FONT = "skyward/MiSansVF.ttf"
MONO = "skyward/KirkMono-Regular.ttf"
MONO_LICENSE = "skyward/KirkMono-OFL.txt"
PROP_DEFAULT = "prop.default"
TASK_PROFILES = "system/etc/task_profiles.json"
MTP_RC = "system/etc/init/skyward-mtp.rc"
BUILD_VERSION = (b"ro.build.version.release", b"ro.build.version.security_patch", b"ro.vendor.build.security_patch")


def lz4(compress, data):
    args = ["lz4", "-l", "-12", "--favor-decSpeed", "-c"] if compress else ["lz4", "-d", "-c"]
    try:
        p = subprocess.run(args, input=data, stdout=subprocess.PIPE)
    except FileNotFoundError:
        raise SystemExit("lz4 command not found; install lz4 (apt install lz4 / brew install lz4 / pacman -S lz4)")
    if p.returncode != 0:
        raise SystemExit(f"lz4 failed: {p.returncode}")
    return p.stdout


def compress(kind, data):
    """The ramdisk archive as the kernel's initramfs unpacker reads it."""
    if kind == "lz4":
        return lz4(True, data)
    if kind == "zstd":
        try:
            import zstandard
        except ImportError:
            raise SystemExit("python module zstandard is missing; run: pip install zstandard")
        return zstandard.ZstdCompressor(level=12, threads=-1).compress(data)
    raise SystemExit(f"unknown compression {kind}")


def without(props, names):
    out = bytearray()
    for line in props.splitlines(keepends=True):
        key = line.split(b"=", 1)[0]
        if key not in names:
            out += line
    return bytes(out)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--stock", required=True, help="the stock vendor_boot the phone was built with")
    ap.add_argument("--out", required=True)
    ap.add_argument("--binary", default=DEFAULT_BINARY)
    ap.add_argument("--system-init", default=DEFAULT_SYSTEM_INIT)
    ap.add_argument("--config", default=DEFAULT_CONFIG)
    ap.add_argument("--font", default=DEFAULT_FONT)
    ap.add_argument("--mono", default=DEFAULT_MONO)
    ap.add_argument("--mono-license", default=DEFAULT_MONO_LICENSE)
    ap.add_argument("--mtp-rc", default=DEFAULT_MTP_RC)
    ap.add_argument("--task-profiles", default=DEFAULT_TASK_PROFILES)
    ap.add_argument("--compress", default="zstd", choices=["lz4", "zstd"])
    ap.add_argument("--usb", action="store_true", help="add the fastboot gadget rule the stock init.rc lacks")
    ap.add_argument("--shot", action="store_true", help="save one frame to /skyward/shot.png four seconds in")
    ap.add_argument("--diag", action="store_true", help="add a service that saves the boot log to persist and reboots")
    a = ap.parse_args()

    read = lambda p: open(p, "rb").read()
    stock_bytes = read(a.stock)
    stock = vb_mod.VendorBoot(stock_bytes)
    print(f"stock: ramdisk {stock.ramdisk_size}, file {len(stock_bytes)}")

    rd = rd_mod.Ramdisk.decode(lz4(False, stock.ramdisk))
    print(f"ramdisk: {len(rd.entries)} entries")
    for e in rd.entries:
        if e.name in ("FFiles",) or e.name.startswith("twres"):
            raise SystemExit(f"{a.stock} holds {e.name}, which is not a stock recovery")

    rd.replace(RECOVERY, read(a.binary))
    # Android 15's libhardware loads every HAL through the linker's sphal
    # namespace, which this recovery's linker configuration lacks (and the
    # 15 linker crashes on); the Android 14 one opens them with plain dlopen.
    libhardware = os.path.join(ASSETS, "libhardware.so")
    if os.path.exists(libhardware) and rd.find("system/lib64/libhardware.so") is not None:
        rd.replace("system/lib64/libhardware.so", read(libhardware))
    for command in COMMANDS:
        rd.link(command, "recovery")
    rd.add(SYSTEM_INIT, 0o755, read(a.system_init))
    rd.add(CONFIG, 0o644, read(a.config))
    rd.add(FONT, 0o644, read(a.font))
    rd.add(MONO, 0o644, read(a.mono))
    rd.add(MONO_LICENSE, 0o644, read(a.mono_license))
    if rd.find(TASK_PROFILES) is None:
        rd.add(TASK_PROFILES, 0o644, read(a.task_profiles))
    rd.add(MTP_RC, 0o644, read(a.mtp_rc))
    if a.shot:
        rd.add("skyward/debug-shot", 0o644, b"")

    # init.rc 是唯一保证会被解析的文件：原厂 init 不读 /system/etc/init 下的零散
    # rc（Skyward 自带的 mtp.rc 因此没生效），所以补的规则直接追加进去。
    # hwservicemanager 在 /vendor 挂上之前就起来了，读的只有 ramdisk 这份清单，
    # 里面没有 Wi-Fi 的 supplicant，vivo 的 wpa_supplicant 注册时会以
    # "must be in VINTF manifest" 被拒，于是整个 Wi-Fi 起不来。碎片目录它不看，
    # 所以直接写进清单本身。
    manifest = rd.find("system/etc/vintf/manifest.xml")
    if b"android.hardware.wifi.supplicant" not in manifest.data:
        hal = read(os.path.join(ASSETS, "wifi-supplicant-hal.xml"))
        rd.replace("system/etc/vintf/manifest.xml", manifest.data.replace(b"</manifest>", hal + b"</manifest>"))

    # AIDL 版 KeyMint：原厂 recovery 的 rc 只起 HIDL 的 keymaster-3/4/5，
    # 而 Skyward 要的是 AIDL 的 android.hardware.security.keymint.IKeyMintDevice/default
    # （界面上的原话：is not running; the phone's key service has to be started first）。
    # ramdisk 里带着这个二进制，且必须在 Skyward 挂真实 vendor 之前由 init 拉起——
    # 挂上之后 ramdisk 那份 /vendor 就被盖住了，路径不复存在（实测直接 exec 会
    # 报 inaccessible）。触发点用和 gatekeeper 同一个 property，那条链路已经验证
    # 是在 vendor 挂载之前跑起来的。
    block = b""
    if a.usb:
        block += read(os.path.join(ASSETS, "usb_block.rc"))
        # 这台机器的 init 不解析 /system/etc/init 下的零散 rc，Skyward 自带的
        # skyward-mtp.rc 因此从没生效过：把它的规则内联进 init.rc。
        block += b"\n# --- skyward mtp (inlined) ---\n" + read(a.mtp_rc)
    if a.diag:
        block += read(os.path.join(ASSETS, "diag_block.rc"))
    # servicemanager 原本 11.67s 才起来，而 keymaster-5-0 在 5.9s 就开始注册：
    # 那时 /dev/binder 上还没有目录，addService 失败后它不会重试，于是整个
    # recovery 里再没有 IKeyMintDevice/default，Skyward 打不开 data。
    # 早一步把目录拉起来（早了之后那次 start 就是空操作，不会重复起）。
    # 注：rc 里的注释只能用 ASCII，中文会破坏 bytes 字面量。
    block += b"""
# --- skyward: bring the service directory up before the key service ---
on init
    start servicemanager

on property:recovery.service=1
    start servicemanager
"""
    init_rc = rd.find("system/etc/init/hw/init.rc")
    rd.replace("system/etc/init/hw/init.rc", init_rc.data + block)
    if a.usb:
        rd.add("skyward/fastboot-usb.sh", 0o755, read(os.path.join(ASSETS, "fastboot-usb.sh")))

    if a.diag:
        rd.add("skyward/diag.sh", 0o755, read(os.path.join(ASSETS, "diag.sh")))

    # gatekeeper 走 Trustonic 的 TA，而不是 AOSP 的软实现。
    # ramdisk 里本来就带着一套自洽的 TEE 实现：vendor/bin/android.hardware.gatekeeper@1.0-service
    # + vendor/lib64/hw/libMcGatekeeper.so + vendor/lib64/libMcClient.so，而
    # init.recovery.platform.rc 在 on init 里建了两条软链：
    #     gatekeeper.default.so   -> libSoftGatekeeper.so     （软实现，永远验不过 TEE 的凭据）
    #     gatekeeper.trustonic.so -> libMcGatekeeper.so
    # 走哪条由 ro.hardware.gatekeeper 决定，而这个属性在 recovery 里是空的（ramdisk 根目录
    # 的 prop.default 会被 boot ramdisk 里的同名文件覆盖，改这里没用）。属性是 ro 的，
    # 起来之后也 setprop 不动。所以直接换文件：把 libSoftGatekeeper.so 的内容换成 Mc 那份，
    # 于是 gatekeeper.default.so 这条默认软链指到真 TEE。
    SOFT_GK = "vendor/lib64/hw/libSoftGatekeeper.so"
    MC_GK = "vendor/lib64/hw/libMcGatekeeper.so"
    soft, mc = rd.find(SOFT_GK), rd.find(MC_GK)
    if mc is None:
        raise SystemExit("the ramdisk carries no Mc gatekeeper to put in the default's place")
    if soft is None:
        rd.add(SOFT_GK, 0o644, mc.data)
        print(f"gatekeeper: {SOFT_GK} added holding the Trustonic TA ({len(mc.data)} bytes)")
    else:
        rd.replace(SOFT_GK, mc.data)
        print(f"gatekeeper: {SOFT_GK} now holds the Trustonic TA ({len(mc.data)} bytes)")

    entry = rd.find(PROP_DEFAULT)
    if entry is None:
        raise SystemExit(f"{PROP_DEFAULT} is not in the ramdisk")
    # 版本三项（ro.build.version.release / *_security_patch）不能剥：removed 之后
    # 属性值会落到别处的旧值（12），Skyward 的 adopt_installed_version 就会去改一个
    # 已经冻结的 ro 属性，bring_up 抛错，后面所有 [service]（mcDriverDaemon 在内）
    # 一个都不会起——TEE 没有，gatekeeper 只能退回软实现。保留原厂值让它对齐。
    props = without(entry.data, (b"ro.hardware.gatekeeper",))
    props += b"\nro.secure=0\nro.adb.secure=0\nro.debuggable=1\nro.ota.allow_downgrade=true\n"
    # gatekeeper 按这个属性选后端：设成 trustonic 才走 TEE 的 TA，否则退化成
    # AOSP 的软实现，handle 格式不对，屏幕锁怎么输都是「不认识的凭据」。
    props += b"ro.hardware.gatekeeper=trustonic\n"
    rd.replace(PROP_DEFAULT, props)

    cpio = rd.encode()
    compressed = compress(a.compress, cpio)
    print(f"ramdisk: {len(rd.entries)} entries, {len(cpio)} bytes raw, {len(compressed)} compressed")
    image = stock.build(compressed)
    out = vb_mod.footed(image, "vendor_boot", len(stock_bytes))
    os.makedirs(os.path.dirname(os.path.abspath(a.out)), exist_ok=True)
    with open(a.out, "wb") as f:
        f.write(out)
    print(f"wrote {a.out}: {len(out)} bytes, sha256 {hashlib.sha256(out).hexdigest()}")


if __name__ == "__main__":
    main()
