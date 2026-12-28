![Skyward Recovery](assets/hero.jpg)

> **本仓库是 iQOO Z8（vivo PD2314 / 天玑 8200）的 Skyward 移植分支。**
> 代码在 [`pd2314` 分支](https://github.com/HU-6-oss/skyward-pd2314)，详细说明见
> [docs/PD2314-iQOO-Z8.md](docs/PD2314-iQOO-Z8.md)：这台机器没有 recovery 分区，
> Skyward 装在 `vendor_boot` 里。

# Skyward

[English](README.md) | 简体中文

Skyward 是使用 Rust 编写的 recovery，从零开始编写。这条分支只做 iQOO Z8，下面列出的功能都在这台机器上实现并实测过。

<p align="center">
  <img src="assets/home.png" width="30%" alt="首页">
  <img src="assets/settings-dark.png" width="30%" alt="深色模式下的设置">
  <img src="assets/time-zone.png" width="30%" alt="时区">
</p>

## 功能

![用锁屏图案或密码解密 data 分区](slides/zh-CN/out/03-decrypt.png)

| 功能 | 在这台机器上 |
| --- | --- |
| 开机、显示、触摸 | MTK DRM 与 `vivo_ts`；滚动和惯性按这台的手感调过 |
| 解密 data | 锁屏图案或密码交给 Trustonic 的 TEE 校验，Android 14 与 15 自动适配；记住密码之后开机会自动解 |
| WLAN | 扫描、连接，芯片固件和原厂一样经 `conninfra_loader` 加载 |
| 连接电脑 | MTP 直通 `/sdcard`，adb 是免授权的 root shell |
| fastbootd | `getvar`、刷 `vendor_boot_a`、`reboot recovery`（bootloader 自己的 fastboot 在这台机器上什么都写不了） |
| 系统更新 | 安装页选 vivo 全量包，按官方逻辑写入另一槽；升级/平刷保留数据、降级清数据；自动把 Skyward 注入新版原厂 `vendor_boot` |
| 振动 | 强度可调（`/sys/class/leds/vibrator` 的 gain），滑条拖动和点按都有反馈 |
| 重启页 | 不列 EDL——联发科没有高通那个 9008 |

## 支持的机型

| 机型 | 代号 | 测试的系统版本 |
| --- | --- | --- |
| iQOO Z8 | `pd2314` | PD2314_A_14.1.16.0.W10.V000L1（Android 14）<br>PD2314C_A_15.2.18.0 / 15.2.19.1.W10（Android 15） |

iQOO Z8 是这条分支唯一支持的机型：没有自己的 recovery 分区（recovery 的 ramdisk 在 `vendor_boot` 里），data 分区由 Trustonic 的 TEE 校验解锁密码。为它做的改动和踩过的坑记在 [docs/PD2314-iQOO-Z8.md](docs/PD2314-iQOO-Z8.md)。

## 安装 Skyward

Skyward 需要已解锁的 bootloader。镜像用 `tools/pd2314/` 下的脚本从原厂 `vendor_boot` 打出（见“构建”），刷入要进 **fastbootd**（不是 bootloader），刷 `vendor_boot_a`，然后重启两次。

```sh
adb reboot fastboot
fastboot getvar is-userspace      # 应为 yes
fastboot flash vendor_boot_a out/skyward-pd2314.img
fastboot reboot
```

系统更新覆盖 `vendor_boot` 时，Skyward 会以新版原厂 `vendor_boot` 为底把自己的 ramdisk 注入进去（包括删掉 `vr.ko` 探针、补齐 Android 15 的 gatekeeper 适配），而不是把旧镜像整份写回，所以跨 Android 大版本后新槽仍能进 Skyward。双槽同步（旧槽保持最新、可回退）见下一节。

Skyward 中的 adb 是 root shell，手机上无需授权：手机处于 recovery 的时候，任何人拿到手机和数据线都能访问其中的存储。在“设置”中关闭 **adb 调试** 之后，adb 不再开启，重新启动后仍然保持关闭，直到再次开启；`adb sideload`、文件传输和 fastboot 在关闭之后照常使用。

## 系统更新与双槽同步

升级/平刷（同版本重装）保留数据，降级才清数据。安装引擎写入新版原厂 `vendor_boot` 后，Skyward 会把自身注入其中；默认不刷写改过的 lk，也不清 `seccfg`（清了会回锁不开机）。

Skyward 只写另一槽，升级后旧槽仍是旧版本且会被 bootloader 标成不可启动；原厂 vota 无法从 Skyward 触发。已验证的双槽同步做法：新槽启动成功后，再进入一次 Skyward，选同一个更新包平刷到旧槽（同版本保留数据，并自动注入旧槽的 `vendor_boot`），重启验证旧槽能开机即可。完整步骤与注意事项见 [docs/PD2314-iQOO-Z8.md](docs/PD2314-iQOO-Z8.md) 的“系统更新与双槽同步”一节。

## 构建

需要 `rust-toolchain.toml` 指定版本的 Rust 与 `aarch64-linux-android` 目标、Android NDK r29、[cargo-ndk](https://github.com/bbqsrc/cargo-ndk)，以及 Python 3（`pip install zstandard`）和 `lz4` 命令行工具（Ubuntu/Debian `apt install lz4`、macOS `brew install lz4`、MSYS2 `pacman -S lz4`）。先编译手机端程序（含双系统启动用的静态 `system-init`），再用 `tools/pd2314/` 的脚本从原厂 `vendor_boot` 打包并去掉 `vr.ko` 探针：

```sh
cargo ndk -t arm64-v8a --platform 30 build --release -p skyward
RUSTFLAGS="-C target-feature=+crt-static" \
  cargo ndk -t arm64-v8a --platform 30 build --release -p skyward-system-init --target-dir target/system-init
python tools/pd2314/pack_pd2314.py --stock /path/to/vendor_boot_stock.img --usb --out out/stage.img
python tools/pd2314/strip_probe.py out/stage.img out/skyward-pd2314.img
```

`--stock` 填原厂 `vendor_boot.img`（从对应版本的 vivo 全量包或线刷包里取，本仓库不提供镜像）。参数含义、刷入步骤与移植细节见 [docs/PD2314-iQOO-Z8.md](docs/PD2314-iQOO-Z8.md)。

## 许可证

[AGPL-3.0-or-later](LICENSE)
