# iQOO Z8（vivo PD2314 / V2314A）移植说明

本仓库是 [Skyward](https://github.com/kirklin/skyward) 的 fork，`pd2314` 分支是 iQOO Z8 的移植。

| | |
| --- | --- |
| 机型 | iQOO Z8（vivo PD2314 / V2314A），2023 年，天玑 8200（MT6895） |
| 屏幕 | 1080 × 2388，480 dpi，圆角 88px |
| 分区 | A/B，**没有 recovery 分区**：原厂 recovery 的 ramdisk 在 `vendor_boot` 里 |
| 系统 | OriginOS 4 / Android 14（`PD2314_A_14.1.16.0.W10.V000L1`） |

## 和一般机型不同的地方

- **没有 recovery 分区**。原厂 `vendor_boot` 里只有一段 fragment（`type = 1`，recovery），所以“刷 recovery”实际是刷 `vendor_boot`，本分支配的是 `devices/pd2314.toml` 而不是一台普通的 recovery 设备。
- **vendor_boot 必须 zstd 压缩**。lz4 打出来的 ramdisk 约 106 MB，超过 bootloader 能接的量，刷进去会卡在 PreLoader（只能 dd 回原厂）。
- **bootloader 的 fastboot 写不了东西**：`fastboot flash vendor_boot_a`（连原厂镜像也一样）、`erase`、`--set-active` 全部 `FAILED (remote: 'unknown reason')`，但 `getvar` 正常。要刷分区只能走 **fastbootd（用户态 fastboot）**，或者 root 下 `dd`。
- **fastbootd 会等 health HAL**：它在碰 USB 之前同步向 HIDL 要 `android.hardware.health`，recovery 里没人跑这个服务就一直等，ep0 不开、UDC 绑不上，页面上永远是“未连接电脑”。本分支自己把 `/vendor/bin/hw/android.hardware.health@2.1-service` 拉起来（只为它短暂挂一下分区），之后 fastboot 才通。
- **Wi-Fi** 用 vivo 自己的 `wpa_supplicant` + `conninfra_loader` 下载芯片固件；`libkeystore-engine-wifi-hidl` 依赖的 `android.system.keystore2-V1-ndk_platform.so` 只在 `/apex/com.android.vndk.v31/lib64` 里，所以 `libraries` 里要带上那一段。

## 已验证可用

- 开机 / 显示（MTK DRM，DSI）/ 触摸（`vivo_ts`）/ 滚动与惯性
- data 解密（Trustonic TEE → keymint → gatekeeper，顺序见下节）
- WLAN：扫描、连接（芯片固件经 `conninfra_loader` 加载）
  - 合并上游 0.6.1 后，跨重启保留网络改走上游的 `/metadata/skyward/networks.json`；原先写在 `/mnt/vendor/persist/skyward-wlan` 的本分支实现已移除，新路径在这台机器上**还没有实测**
- MTP（`/sdcard` 直接可写）、adb
- fastbootd：`fastboot devices` / `getvar` / `flash vendor_boot_a`（128 MB，约 14 MB/s）/ `reboot recovery`
- 从 fastboot 回恢复模式时自动解密 data
- 重启页不列 EDL（[device] edl = false；联发科没有高通那个 9008）

## 解密 data 实际需要补的三件事

原厂 `init.recovery.platform.rc` 里那串顺序（mobicore → keymaster → gatekeeper）只是骨架，
照抄还解不开。实测卡住的是三处，缺一处就是「图案错误」或「未能打开 data 分区」：

1. **gatekeeper 必须走 Trustonic 的 TA。** 后端由 `ro.hardware.gatekeeper` 选，而这个
   属性在 recovery 里始终是空的：ramdisk 根目录 `prop.default` 里的值会被 boot ramdisk
   的同名文件覆盖，改了没用，ro 属性起来之后又 setprop 不动。ramdisk 里本来就带着一套
   自洽的 TEE 实现（`vendor/bin/android.hardware.gatekeeper@1.0-service` +
   `libMcGatekeeper.so` + `libMcClient.so`），`init.recovery.platform.rc` 也已把它软链成
   `gatekeeper.trustonic.so`。所以打包时直接把 `libSoftGatekeeper.so` 的内容换成 Mc 那份，
   让 `gatekeeper.default.so` 这条默认软链指到真 TEE。AOSP 的软实现拿 TEE 写的
   password_handle 永远验不过，换什么编码都一样。
2. **servicemanager 要早于 keymint。** 原厂 11.67s 才起它，而 `keymaster-5-0` 5.9s 就开始
   注册：目录还不存在，`addService` 静默失败且不重试，于是整个 recovery 里没有
   `IKeyMintDevice/default`，data 永远打不开。在 init.rc 里用 `on init` 提前拉起即可
   （5.46s 起，keymint 5.54s 注册成功）。
3. **不要重启 servicemanager。** Skyward 为了让它重读刚写进 `/vendor/etc/vintf` 的描述，
   会 `ctl.restart` 它——注册全丢；补救用的 `register_again` 是「先 stop 再 start」，
   而这台机器的 init **接受 stop、拒绝 start**（日志里一行都不留），那个 stop 会把
   keymint 直接 SIGKILL，之后再也起不来。本分支跳过这一段，代价只是描述要下次开机
   才被读到。

图案凭据是 `'1' + 点序号` 的 ASCII 字节，并且**重访同一个点不追加**：
`1-2-3-5-7-8-9-6-5-4` 发 9 个字节能开，发 10 个（含重复的 5）打不开。

## 刷入

```bash
# 1. 编译手机端程序（需要 NDK r29 与 cargo-ndk）
cargo ndk -t arm64-v8a --platform 30 build --release -p skyward

# 2. 打包。--stock 用手机原厂 vendor_boot；其余路径都有默认值
#    （target/ 下的产物、resources/fonts、devices/pd2314.toml、pack crate 的 rc）
python tools/pd2314/pack_pd2314.py --stock /path/to/vendor_boot_stock.img --usb --out out/stage.img
# 去掉 vivo 的 vr.ko 探针（它由 initramfs 提前加载，rmmod 不掉）
python tools/pd2314/strip_probe.py out/stage.img out/skyward-pd2314.img

# 3. 进 fastbootd（不是 bootloader）
adb reboot fastboot
fastboot getvar is-userspace      # 应为 yes
fastboot flash vendor_boot_a out/skyward-pd2314.img
fastboot reboot
```

`--compress` 默认已是 `zstd`（lz4 打出来的 ramdisk 超过 bootloader 能接的量）；
`--usb` 补的是原厂 init.rc 里缺的 fastboot gadget 规则，不加则 fastbootd 绑不上端口。

刷完**要重启两次**新镜像才生效：第一次仍然跑旧的那份 ramdisk（实测，两次都是一样的现象）。

## 回滚

原厂 `vendor_boot` 备份在电脑上（本仓库不含镜像）。回滚同样通过 fastbootd：

```bash
fastboot flash vendor_boot_a /path/to/vendor_boot_stock.img
```

## 已知问题

- 截图还没验证：recovery 里没有 surfaceflinger，`adb exec-out screencap -p` 拿到的是空文件；Skyward 自己的截图键也还没试过。
- 上游 Skyward 其余功能（双系统、安装页刷机、在线更新、备份与恢复、内置文件管理、终端、清空数据、替换原厂 recovery）在这台机器上都还没有逐项验证。
- 振动只能走 LED class（`/sys/class/leds/vibrator`），这台的七个输入设备 `capabilities/ff` 全是 0。
- 状态栏温度和网络速度是上下两行（照原厂排版），`A` 槽位徽标是深色底。
- 刷 super 里的逻辑分区仍建议用 Skyward 自己的安装页，而不是 fastbootd。
