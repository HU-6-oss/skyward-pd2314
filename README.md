![Skyward Recovery](assets/hero.jpg)

> **This fork carries the iQOO Z8 (vivo PD2314, Dimensity 8200) Skyward port.**
> The work is on the [`pd2314` branch](https://github.com/HU-6-oss/skyward-pd2314);
> see [docs/PD2314-iQOO-Z8.md](docs/PD2314-iQOO-Z8.md). This phone has no recovery
> partition: Skyward lives in `vendor_boot`.

# Skyward

English | [简体中文](README.zh-CN.md)

Skyward is a recovery written in Rust, from scratch. This branch is only for the iQOO Z8; everything listed below is implemented and tried on that phone.

<p align="center">
  <img src="assets/home.png" width="30%" alt="Home">
  <img src="assets/settings-dark.png" width="30%" alt="Settings in dark mode">
  <img src="assets/time-zone.png" width="30%" alt="Time zone">
</p>

## Features

![The data partition opens with the screen lock](slides/en/out/03-decrypt.png)

| Feature | On this phone |
| --- | --- |
| Booting, display, touch | MTK DRM and `vivo_ts`; scrolling and its inertia tuned to this panel |
| Opening data | The screen lock is checked by the Trustonic TEE, on both Android 14 and 15; with the password kept, a start opens it by itself |
| Wi-Fi | Scan and join, the chip's firmware brought up through `conninfra_loader` as on stock |
| The computer | MTP over `/sdcard`, and adb as a root shell that asks nothing |
| fastbootd | `getvar`, flashing `vendor_boot_a`, `reboot recovery` (the bootloader's own fastboot writes nothing on this phone) |
| System updates | A vivo full package from the Install page is written to the other slot the way vivo's recovery does; upgrades and reinstalls keep data, downgrades wipe; Skyward is injected into the new stock `vendor_boot` |
| Vibration | Strength adjustable through the LED `gain`; slider drags and taps both give feedback |
| The restart page | No EDL entry -- a MediaTek phone has no 9008 |

## Supported devices

| Device | Codename | Tested system version |
| --- | --- | --- |
| iQOO Z8 | `pd2314` | PD2314_A_14.1.16.0.W10.V000L1 (Android 14)<br>PD2314C_A_15.2.18.0 / 15.2.19.1.W10 (Android 15) |

The iQOO Z8 is the only device this branch supports: it has no recovery partition of its own (the recovery ramdisk lives in `vendor_boot`), and the data partition is unlocked by the Trustonic TEE. What it takes is written down in [docs/PD2314-iQOO-Z8.md](docs/PD2314-iQOO-Z8.md).

## Installing Skyward

Skyward needs an unlocked bootloader. The image is built from the stock `vendor_boot` with the scripts under `tools/pd2314/` (see Building), and flashed through **fastbootd** rather than the bootloader into `vendor_boot_a`, then reboot twice.

```sh
adb reboot fastboot
fastboot getvar is-userspace      # should say yes
fastboot flash vendor_boot_a out/skyward-pd2314.img
fastboot reboot
```

When a system update writes `vendor_boot`, Skyward lays its own ramdisk into the new stock image (dropping the `vr.ko` probe and carrying the Android 15 gatekeeper fix) instead of writing the old image back, so the new slot still enters Skyward across an Android version change. Syncing both slots (old slot at the same version, bootable again) is the next section.

adb in Skyward is a root shell that needs no authorization on the phone: anyone with the phone and a cable can reach its storage while it is in recovery. **adb debugging** in Settings turns it off, and it stays off across restarts until it is turned on again; `adb sideload`, file transfer and fastboot work either way.

## System updates and syncing both slots

Upgrades and reinstalls of the same version keep user data; only downgrades wipe. After the engine writes the new stock `vendor_boot`, Skyward injects itself into it. By default the modified `lk` is left alone, and `seccfg` is not cleared (clearing it locks the bootloader and the phone will not start).

Skyward only writes the other slot, so after an upgrade the old slot still holds the old version and is marked unbootable by the bootloader; vivo's stock vota sync cannot be triggered from Skyward. The verified way to sync both slots: once the new slot has booted successfully, enter Skyward again and flash the same update package to the old slot (same version, data kept, Skyward injected into the old slot's `vendor_boot`), then reboot and check the old slot starts. The full steps and caveats are in [docs/PD2314-iQOO-Z8.md](docs/PD2314-iQOO-Z8.md) (section "系统更新（vivo 全量包）与双槽同步").

## Building

Needs the Rust version named in `rust-toolchain.toml` with the `aarch64-linux-android` target, Android NDK r29, [cargo-ndk](https://github.com/bbqsrc/cargo-ndk), Python 3 with `pip install zstandard`, and an `lz4` command-line tool (Ubuntu/Debian `apt install lz4`, macOS `brew install lz4`, MSYS2 `pacman -S lz4`). Build the phone programs first (including the static `system-init`), then pack the image from the stock `vendor_boot` and drop the `vr.ko` probe with the scripts under `tools/pd2314/`:

```sh
cargo ndk -t arm64-v8a --platform 30 build --release -p skyward
RUSTFLAGS="-C target-feature=+crt-static" \
  cargo ndk -t arm64-v8a --platform 30 build --release -p skyward-system-init --target-dir target/system-init
python tools/pd2314/pack_pd2314.py --stock /path/to/vendor_boot_stock.img --usb --out out/stage.img
python tools/pd2314/strip_probe.py out/stage.img out/skyward-pd2314.img
```

`--stock` is the stock `vendor_boot.img` (taken from the matching vivo full package or firmware package; no images ship in this repository). For the flags, flashing steps and porting notes see [docs/PD2314-iQOO-Z8.md](docs/PD2314-iQOO-Z8.md).

## License

[AGPL-3.0-or-later](LICENSE)
