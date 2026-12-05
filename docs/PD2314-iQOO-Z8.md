# iQOO Z8（vivo PD2314 / V2314A）移植说明

本仓库是 [Skyward](https://github.com/kirklin/skyward) 的 fork，`pd2314` 分支是 iQOO Z8 的移植。

| | |
| --- | --- |
| 机型 | iQOO Z8（vivo PD2314 / V2314A），2023 年，天玑 8200（MT6895） |
| 屏幕 | 1080 × 2388，480 dpi，圆角 88px |
| 分区 | A/B，**没有 recovery 分区**：原厂 recovery 的 ramdisk 在 `vendor_boot` 里 |
| 系统 | OriginOS 4 / Android 14（`PD2314C_A_14.1.16.0.W10`） |

## 和一般机型不同的地方

- **没有 recovery 分区**。原厂 `vendor_boot` 里只有一段 fragment（`type = 1`，recovery），所以“刷 recovery”实际是刷 `vendor_boot`，本分支配的是 `devices/pd2314.toml` 而不是一台普通的 recovery 设备。
- **vendor_boot 必须 zstd 压缩**。lz4 打出来的 ramdisk 约 106 MB，超过 bootloader 能接的量，刷进去会卡在 PreLoader（只能 dd 回原厂）。
- **bootloader 的 fastboot 写不了东西**：`fastboot flash vendor_boot_a`（连原厂镜像也一样）、`erase`、`--set-active` 全部 `FAILED (remote: 'unknown reason')`，但 `getvar` 正常。要刷分区只能走 **fastbootd（用户态 fastboot）**，或者 root 下 `dd`。
- **fastbootd 会等 health HAL**：它在碰 USB 之前同步向 HIDL 要 `android.hardware.health`，recovery 里没人跑这个服务就一直等，ep0 不开、UDC 绑不上，页面上永远是“未连接电脑”。本分支自己把 `/vendor/bin/hw/android.hardware.health@2.1-service` 拉起来（只为它短暂挂一下分区），之后 fastboot 才通。
- **Wi-Fi** 用 vivo 自己的 `wpa_supplicant` + `conninfra_loader` 下载芯片固件；`libkeystore-engine-wifi-hidl` 依赖的 `android.system.keystore2-V1-ndk_platform.so` 只在 `/apex/com.android.vndk.v31/lib64` 里，所以 `libraries` 里要带上那一段。

## 已验证可用

- 开机 / 显示（MTK DRM，DSI）/ 触摸（`vivo_ts`）/ 滚动与惯性
- data 解密（Trustonic TEE → keymint → gatekeeper，按原厂 `init.recovery.platform.rc` 的顺序）
- WLAN：扫描、连接、**记住密码并在下次启动自动连接**（存 `/mnt/vendor/persist/skyward-wlan`，0600）
- MTP（`/sdcard` 直接可写）、adb、截图
- fastbootd：`fastboot devices` / `getvar` / `flash vendor_boot_a`（128 MB，约 14 MB/s）/ `reboot recovery`
- 从 fastboot 回恢复模式时自动解密 data
- 重启页不列 EDL（[device] edl = false；联发科没有高通那个 9008）

## 刷入

```bash
# 1. 构建（需要 NDK r29）
STOCK_VENDOR_BOOT=/path/to/vendor_boot.img ./build-pd2314.sh

# 2. 进 fastbootd（不是 bootloader）
adb reboot fastboot
fastboot getvar is-userspace      # 应为 yes
fastboot flash vendor_boot_a out/skyward-pd2314.img
fastboot reboot
```

## 回滚

原厂 `vendor_boot` 备份在电脑上（本仓库不含镜像）。回滚同样通过 fastbootd：

```bash
fastboot flash vendor_boot_a /path/to/vendor_boot_stock.img
```

## 已知问题

- 振动只能走 LED class（`/sys/class/leds/vibrator`），这台的七个输入设备 `capabilities/ff` 全是 0。
- 状态栏温度和网络速度是上下两行（照原厂排版），`A` 槽位徽标是深色底。
- 刷 super 里的逻辑分区仍建议用 Skyward 自己的安装页，而不是 fastbootd。
