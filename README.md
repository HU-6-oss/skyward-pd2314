![Skyward Recovery](assets/hero.jpg)

> **This fork carries the iQOO Z8 (vivo PD2314, Dimensity 8200) port, not plain Skyward.**
> The work is on the [`pd2314` branch](https://github.com/HU-6-oss/skyward-pd2314);
> see [docs/PD2314-iQOO-Z8.md](docs/PD2314-iQOO-Z8.md). This phone has no recovery
> partition: Skyward lives in `vendor_boot`.

# Skyward

English | [简体中文](README.zh-CN.md)

Skyward is a recovery written in Rust, from scratch.

<p align="center">
  <img src="assets/home.png" width="30%" alt="Home">
  <img src="assets/settings-dark.png" width="30%" alt="Settings in dark mode">
  <img src="assets/time-zone.png" width="30%" alt="Time zone">
</p>

## Features

This branch is only for the iQOO Z8. What follows was **tried on the phone**:

![The data partition opens with the screen lock](slides/en/out/03-decrypt.png)

| Feature | On this phone |
| --- | --- |
| Booting, display, touch | MTK DRM and `vivo_ts`; scrolling and its inertia tuned to this panel |
| Opening data | The screen lock is checked by the Trustonic TEE; with the password kept, a start opens it by itself |
| Wi-Fi | Scan and join, the chip's firmware brought up through `conninfra_loader` as on stock |
| The computer | MTP over `/sdcard`, and adb as a root shell that asks nothing |
| fastbootd | `getvar`, flashing `vendor_boot_a`, `reboot recovery` (the bootloader's own fastboot writes nothing on this phone) |
| System updates | A vivo full package from the Install page is written to the other slot the way vivo's recovery does; upgrades and reinstalls keep data, downgrades wipe; Skyward is injected into the new stock `vendor_boot` (tried on Android 14 and 15) |
| Vibration | Strength adjustable through the LED `gain`; slider drags and taps both give feedback |
| The restart page | No EDL entry -- a MediaTek phone has no 9008 |

The rest of what Skyward does -- a second system, flashing super and its logical
partitions directly, updates over Wi-Fi, backup and restore, the
built-in file manager, the terminal, wiping, replacing the stock recovery -- has
**not been tried one by one on this phone**.  It shares the same UI and filesystem
code as the list above, so whether it runs here is a matter of trying it; what is
tried goes into that table and into [docs/PD2314-iQOO-Z8.md](docs/PD2314-iQOO-Z8.md).

The branch has been brought up to upstream Skyward 0.6.1 (wipe choices, backup
names, a text editor, log export, adb and WLAN switches kept between starts and
more).  Those features are upstream's and share the same untried status here.  The
Wi-Fi network kept between starts is now upstream's (`/metadata/skyward/networks.json`)
in place of this branch's own file on `persist`, and that path has not been tried on
this phone yet.

## Supported devices

| Device | Codename | Tested system version |
| --- | --- | --- |
| iQOO Z8 | `pd2314` | PD2314_A_14.1.16.0.W10.V000L1 (Android 14)<br>PD2314C_A_15.2.18.0 / 15.2.19.1.W10 (Android 15) |

The iQOO Z8 is where this branch comes from: its data partition opens in
recovery, and the screen lock is checked by the Trustonic TEE rather than
AOSP's software gatekeeper. What that takes on a MediaTek phone that keeps
its recovery ramdisk in `vendor_boot` and has no recovery partition of its
own is in [docs/PD2314-iQOO-Z8.md](docs/PD2314-iQOO-Z8.md).

## Installing Skyward

Skyward needs an unlocked bootloader. This phone has no recovery partition of its
own -- the stock recovery ramdisk lives in `vendor_boot` -- so the image is built and
flashed by hand: [docs/PD2314-iQOO-Z8.md](docs/PD2314-iQOO-Z8.md) has the two steps,
the scripts under `tools/pd2314/` build it from the stock `vendor_boot`, and the
flash goes through **fastbootd** rather than the bootloader, into `vendor_boot_a`.
Reboot twice; the first start still runs the old ramdisk.

```sh
adb reboot fastboot
fastboot getvar is-userspace      # should say yes
fastboot flash vendor_boot_a out/skyward-pd2314.img
fastboot reboot
```

Afterwards Skyward updates itself over Wi-Fi from its newest release, on the
Skyward update page in Settings; a newer image, unzipped, also installs from its own
Install page. When a system update writes `vendor_boot`, Skyward lays its own
ramdisk into the new stock image (dropping the `vr.ko` probe and carrying the
Android 15 gatekeeper fix) instead of writing the old image back, so the new slot
still enters Skyward across an Android version change. To sync both slots (the old
slot at the same version, bootable again), see below.

adb in Skyward is a root shell that needs no authorization on the phone: anyone
with the phone and a cable can reach its storage while it is in recovery. **adb
debugging** in Settings turns it off, and it stays off across restarts until it is
turned on again; `adb sideload`, file transfer and fastboot work either way.

## System updates and syncing both slots

Upgrades and reinstalls of the same version keep user data; only downgrades wipe.
After the engine writes the new stock `vendor_boot`, Skyward injects itself into
it. By default the modified `lk` is left alone, and `seccfg` is not cleared
(clearing it locks the bootloader and the phone will not start).

Skyward only writes the other slot, so after an upgrade the old slot still holds
the old version and is marked unbootable by the bootloader; vivo's stock vota sync
cannot be triggered from Skyward. The verified way to sync both slots: once the new
slot has booted successfully, enter Skyward again and flash the same update package
to the old slot (same version, data kept, Skyward injected into the old slot's
`vendor_boot`), then reboot and check the old slot starts. The full steps and
caveats are in [docs/PD2314-iQOO-Z8.md](docs/PD2314-iQOO-Z8.md) (section
"系统更新（vivo 全量包）与双槽同步").

## How dual boot works

> This describes upstream Skyward's implementation. **It has not been verified on
> this phone** -- it uses the parts the feature table above lists as untried.

Skyward installs a second system beside the one in the phone's own partitions,
whether that is HyperOS or a custom ROM, and switches between them from **Dual boot**
on its home page. The second system's root is a file in the data partition that the
filesystem may neither move nor delete, read and written through the partition
itself; the boot images of both systems are kept in another such file. A switch
writes only the boot and init_boot partitions of the slot that starts next, and
keeps each step on /metadata first, so a switch cut off by a loss of power is
finished when Skyward next starts. vendor_boot, dtbo, recovery, vbmeta, the firmware
and super stay as they are, and the second system starts with the installed
system's vendor_boot and dtbo.

Before anything else writes the boot partitions, Skyward puts the installed system's
boot images back: an install, a slot switch, fastboot, a factory reset, and a backup
or restore of the boot partitions. The second system waits while a system update is
still to be merged, and backups of the data partition leave it out.

A second system installs from a zip on the Install page, as any other package does:

| File | What it holds |
| --- | --- |
| `system.toml` | `id`, `name`, `version` and `filesystem`; `init`, the program the root starts with, `/sbin/init` unless given; `minimum`, the least room the root takes, in bytes |
| `boot.img` | The kernel the bootloader starts |
| `rootfs.img` | The root filesystem's image, of the `filesystem` named |
| `init_boot.img` | Only for a system with a first ramdisk of its own |

A system without an init_boot image of its own starts from one Skyward makes. Its
program loads the installed system's first-stage kernel modules the way that
system's first stage loads them, with their soft dependencies and the settings the
kernel command line gives them, finds the root in the data partition, mounts it and
starts `init` there. If anything stops it, it brings Skyward up, as a failed start
of the installed system ends in the recovery: it leaves the reason in misc, unpacks
the ramdisk of the slot's recovery partition over its own, as the kernel unpacks it
when the bootloader starts the recovery, and hands over to Skyward's first program,
so Skyward comes up however the bootloader treats a restart. Skyward shows why, and
the second system still starts next until the user switches on Dual boot. A start
that stops moving restarts into the recovery instead, and a phone restarted before
the hand-over finds the same request in misc at its next start, which brings
Skyward up before anything else. Where Skyward comes up neither way, the phone stays
where it stopped, and never starts the same again and again. A system with a first
ramdisk of its own finds Skyward's program at `/skyward/map`, which lays the root
out as a block device and prints its node. Each switch to the second system writes
its init_boot image with the program of the Skyward that switches, so an updated
Skyward starts it with the new program.

A running system switches by writing `boot-recovery` with
`--switch_system=installed`, or `--switch_system=` and the second system's `id`, to
misc, and restarting into recovery. Where the bootloader starts the slot again, as
the 13 Ultra's can with a USB cable in, Skyward's program finds the request in misc
at the next start and brings Skyward up before anything else.

## Building

Skyward builds with the version of Rust that `rust-toolchain.toml` names, with its
`aarch64-linux-android` target, the Android NDK r29 and
[cargo-ndk](https://github.com/bbqsrc/cargo-ndk). The recovery service is built for
the phone, and the packer for the computer:

```sh
cargo ndk -t arm64-v8a --platform 30 build --release -p skyward
cargo build --release -p skyward-pack
```

The second system's first program runs before any library is there to load, so it
is built as a static program:

```sh
RUSTFLAGS="-C target-feature=+crt-static" cargo ndk -t arm64-v8a --platform 30 build --release -p skyward-system-init --target-dir target/system-init
```

The packer takes the stock recovery partition out of the build's full update
package on Xiaomi's server, reading only the part of the package the partition is
in, and checks its SHA-256 against the device file:

> This branch is only for the iQOO Z8. That phone has no recovery partition, and
> `skyward-pack` does not cross compile from Windows, so its image does not come
> from `skyward-pack` below but from the two scripts under `tools/pd2314/`; see
> [docs/PD2314-iQOO-Z8.md](docs/PD2314-iQOO-Z8.md). What follows is the upstream
> packing description, still using a Xiaomi phone (nezha) as its example.

```sh
target/release/skyward-pack stock --config devices/nezha.toml --out target/stock/nezha/recovery.img
```

Then it builds the image on top of it:

```sh
target/release/skyward-pack recovery \
  --stock target/stock/nezha/recovery.img \
  --binary target/aarch64-linux-android/release/skyward \
  --system-init target/system-init/aarch64-linux-android/release/system-init \
  --config devices/nezha.toml \
  --font resources/fonts/MiSansVF.ttf \
  --mono resources/fonts/KirkMono-Regular.ttf \
  --mono-license resources/fonts/KirkMono-OFL.txt \
  --out target/skyward-nezha.img
```

Tests and lints run on the computer; what runs only on the phone is linted for it:

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo ndk -t arm64-v8a --platform 30 clippy --workspace --all-targets -- -D warnings
```

The tests whose names start with `on_the_phone` make filesystems, mount them and
set encryption keys, which only a phone does. With a phone in Skyward attached over
adb, its data partition open, `cargo ndk` pushes each test program to the phone and
runs it there, one test at a time:

```sh
cargo ndk -t arm64-v8a --platform 30 test -p skyward -p skyward-block -p skyward-files -p skyward-install -p skyward-mtp -p skyward-vab on_the_phone -- --test-threads=1
```

`skyward-preview` draws the pages on the computer, as PNG files, without a phone:
each page whole, as a long screenshot shows it, in the states it can be in, and the
screen at moments of touches and motion. `--lang` picks the language by a locale
such as `en` or `zh-TW`:

```sh
cargo run --release -p skyward-preview -- target/preview --lang en
```

### Translations

Each language's texts are one file in `crates/skyward-ui/locales`, named by its
locale: `tr.toml`, `pt-BR.toml`. `en.toml` is the reference, with a comment on
where each text shows. The build reads every file and stops on a text that is
missing, or that names a value in braces the English text does not.

To correct a translation, change its text in the language's file. To check how it
looks, draw the pages in that language with `skyward-preview --lang`. With each
page, it says which texts did not fit their place: `cut short in` for a text that
ends in an ellipsis, `set at 80% in` for a label set smaller to fit its key, button
or slider, `past the edge in` for a text that runs off the screen, and `overlap in`
for two texts that run into each other.

## License

[AGPL-3.0-or-later](LICENSE)
