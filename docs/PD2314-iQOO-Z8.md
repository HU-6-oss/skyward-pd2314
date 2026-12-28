# iQOO Z8（vivo PD2314 / V2314A）移植说明

本仓库是 [Skyward](https://github.com/kirklin/skyward) 的 fork，`pd2314` 分支是 iQOO Z8 的移植。

| | |
| --- | --- |
| 机型 | iQOO Z8（vivo PD2314 / V2314A），2023 年，天玑 8200（MT6895） |
| 屏幕 | 1080 × 2388，480 dpi，圆角 88px |
| 分区 | A/B，**没有 recovery 分区**：原厂 recovery 的 ramdisk 在 `vendor_boot` 里 |
| 系统 | Android 14（`PD2314_A_14.1.16.0.W10.V000L1`）与 Android 15（`PD2314C_A_15.2.18.0` / `15.2.19.1`） |

## 和一般机型不同的地方

- **没有 recovery 分区**。原厂 `vendor_boot` 里只有一段 fragment（`type = 1`，recovery），所以“刷 recovery”实际是刷 `vendor_boot`，本分支配的是 `devices/pd2314.toml` 而不是一台普通的 recovery 设备。
- **vendor_boot 必须 zstd 压缩**。lz4 打出来的 ramdisk 约 106 MB，超过 bootloader 能接的量，刷进去会卡在 PreLoader（只能 dd 回原厂）。
- **bootloader 的 fastboot 写不了东西**：`fastboot flash vendor_boot_a`（连原厂镜像也一样）、`erase`、`--set-active` 全部 `FAILED (remote: 'unknown reason')`，但 `getvar` 正常。要刷分区只能走 **fastbootd（用户态 fastboot）**，或者 root 下 `dd`。
- **fastbootd 会等 health HAL**：它在碰 USB 之前同步向 HIDL 要 `android.hardware.health`，recovery 里没人跑这个服务就一直等，ep0 不开、UDC 绑不上，页面上永远是“未连接电脑”。本分支自己把 `/vendor/bin/hw/android.hardware.health@2.1-service` 拉起来（只为它短暂挂一下分区），之后 fastboot 才通。
- **Wi-Fi** 用 vivo 自己的 `wpa_supplicant` + `conninfra_loader` 下载芯片固件；`libkeystore-engine-wifi-hidl` 依赖的 `android.system.keystore2-V1-ndk_platform.so` 只在 `/apex/com.android.vndk.v31/lib64` 里，所以 `libraries` 里要带上那一段。

## 已验证可用

- 开机 / 显示（MTK DRM，DSI）/ 触摸（`vivo_ts`）/ 滚动与惯性
- data 解密（Trustonic TEE → keymint → gatekeeper，顺序见下节）
- WLAN：扫描、连接（芯片固件经 `conninfra_loader` 加载）；跨重启保留走 `/metadata/skyward/networks.json`（这条路径还没有实测）
- MTP（`/sdcard` 直接可写）、adb
- fastbootd：`fastboot devices` / `getvar` / `flash vendor_boot_a`（128 MB，约 14 MB/s）/ `reboot recovery`
- 从 fastboot 回恢复模式时自动解密 data
- 系统更新：安装页选 vivo 全量包（如 `15.2.19.1.zip`）按官方逻辑写入非活动槽；升级/同版本平刷保留数据，降级清数据；安装后自动把 Skyward 注入新版原厂 `vendor_boot`（见下文）
- Android 15 解密：新版 `vendor_boot` 里 gatekeeper 的适配（缺 `libSoftGatekeeper.so` 时用 `libMcGatekeeper.so` 补建，`prop.default` 写 `ro.hardware.gatekeeper=trustonic`；恢复环境用 Android 14 的 `libhardware.so`）
- 振动：强度可调（LED 通道写 gain），滑条拖动和点按都有反馈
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
RUSTFLAGS="-C target-feature=+crt-static" \
  cargo ndk -t arm64-v8a --platform 30 build --release -p skyward-system-init --target-dir target/system-init

# 2. 打包。需要 Python 3 + zstandard（pip install zstandard）和 lz4 命令行工具；
#    --stock 用手机原厂 vendor_boot（从对应版本的 vivo 全量包/线刷包里取，仓库不提供），
#    其余路径都有默认值（target/ 下的产物、resources/fonts、devices/pd2314.toml、pack crate 的 rc）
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

## 系统更新（vivo 全量包）与双槽同步

安装页选手机里的 vivo 全量更新包（zip），Skyward 按 vivo 官方恢复的逻辑调用 `update_engine_sideload`：

- 主 payload 和 `oem_zip/` 里的 OEM / VGC / dyn 子包一起交给引擎，安装后跑 dyn 子包（会先在 `/data/vivo-common/dyn/system_dyn.img` 预置文件再运行）；
- **数据策略**：升级或同版本平刷**保留数据**（清掉引擎写进 misc 的 BCB wipe）；降级才清数据；
- **lk 保护**：本机 lk 是改过的，引擎对 `lk_a`/`lk_b` 的写入被重定向到临时 loop 设备，默认不碰真实 lk。安装页两个独立开关：「刷写 lk」（可选自定义 `lk.img`，否则用包内原厂 lk）和「清除 seccfg 分区」（**会回锁、导致不开机**；救回见 2026-12-26 记录里的 `veify unlock`）；「去除 vr.ko 探针」默认开；
- **自动注入 Skyward**：引擎写入新版原厂 `vendor_boot` 后，不是把旧镜像整份写回，而是以新原厂镜像为底，把 Skyward 的 ramdisk 内容注入进去（`system/bin/recovery`、`skyward/*`、init.rc 追加段、manifest 的 supplicant HAL、`prop.default`、gatekeeper 库、`task_profiles`），删掉 `vr.ko` 探针，zstd 重压后补未签名 AVB footer 写回目标槽并回读校验。所以跨 Android 大版本后新槽依然能进 Skyward；
- 15 的 gatekeeper 适配见上文；Skyward 启动时按已安装系统的属性补设 `ro.hardware.gatekeeper`（Android 15 为 `trustonic`），14/15 都能自动解密。

### 双槽同步

Skyward 从活动槽升级后，新系统在另一槽，**旧槽仍是旧版本**，并且会被 bootloader 标成 unbootable（`bootctl is-slot-bootable` 失败），进不去也回退不了。原厂的双槽同步（vota）没法借用：`/data/vivo-common/vota` 下只有空 `device/`，`vota_client` 只是读写 DOTA 信息的小工具，没有服务入口；`com.vivo.cota` 是下载校验后调官方 recovery，不会在系统内平刷旧槽。Skyward 本身只存在于 `vendor_boot` 的恢复 ramdisk，正常开机进 Android 不会执行它，所以做不到“系统内自动再装一次”。

已验证的做法是**在第二个槽启动成功后，再进一次 Skyward，把同一个包平刷到旧槽**：

1. 给新版本打一份同基座的 Skyward 镜像：从更新包里解出原厂 `vendor_boot.img`，按上面「刷入」两步打包（`pack_pd2314.py --stock <vendor_boot.img> --usb --out out/stage.img` → `strip_probe.py out/stage.img out/skyward-pd2314-15.img`），刷进新槽的 `vendor_boot_b`（fastbootd 或 root dd）。新槽的 `vendor_boot` 若还是原厂签名版，先做这一步。
2. 重启进 Skyward（在新槽），选手机上同一个更新包安装到旧槽。同版本属平刷：数据保留，引擎写完后自动把 Skyward 注入旧槽的 `vendor_boot_a`。安装页选项保持默认（刷写 lk 关、清除 seccfg 关、去探针开）。
3. 重启验证旧槽能正常开机。此时两槽系统与 `vendor_boot` 一致，旧槽恢复 bootable/successful，之后 OTA 回到“装到非活动槽”的常规循环。

说明：重启后电脑要重插数据线才会识别（系统/Skyward/fastbootd 都一样）；这一步在 15.2.19.1 上实测通过（B 槽已是 15.2.19.1 后用同一包平刷 A 槽）。

## 回滚

原厂 `vendor_boot` 备份在电脑上（本仓库不含镜像）。回滚同样通过 fastbootd：

```bash
fastboot flash vendor_boot_a /path/to/vendor_boot_stock.img
```

## 已知问题

- 截图还没验证：recovery 里没有 surfaceflinger，`adb exec-out screencap -p` 拿到的是空文件；Skyward 自己的截图键也还没试过。
- 振动走 LED class（`/sys/class/leds/vibrator`），这台的七个输入设备 `capabilities/ff` 全是 0；强度通过给该 LED 的 `gain` 写档位实现，滑条按 0.05 步进触发。
- 状态栏温度和网络速度是上下两行（照原厂排版），`A` 槽位徽标是深色底。
- 每次重启后电脑要物理重插数据线才枚举设备（系统 / Skyward / fastbootd 都一样，只显示充电）。
