![Skyward Recovery](assets/hero.jpg)

> **本仓库是 iQOO Z8（vivo PD2314 / 天玑 8200）的移植分支，不是原版 Skyward。**
> 代码在 [`pd2314` 分支](https://github.com/HU-6-oss/skyward-pd2314)，移植说明见
> [docs/PD2314-iQOO-Z8.md](docs/PD2314-iQOO-Z8.md)：这台机器没有 recovery 分区，
> Skyward 装在 `vendor_boot` 里。

# Skyward

[English](README.md) | 简体中文

Skyward 是使用 Rust 编写的 recovery，从零开始编写。

<p align="center">
  <img src="assets/home.png" width="30%" alt="首页">
  <img src="assets/settings-dark.png" width="30%" alt="深色模式下的设置">
  <img src="assets/time-zone.png" width="30%" alt="时区">
</p>

## 功能

这条分支只做 iQOO Z8。下面这些是**在这台机器上实测验证过**的：

![用锁屏图案或密码解密 data 分区](slides/zh-CN/out/03-decrypt.png)

| 功能 | 在这台机器上 |
| --- | --- |
| 开机、显示、触摸 | MTK DRM 与 `vivo_ts`；滚动和惯性按这台的手感调过 |
| 解密 data | 锁屏图案或密码交给 Trustonic 的 TEE 校验；记住密码之后开机会自动解 |
| WLAN | 扫描、连接，芯片固件和原厂一样经 `conninfra_loader` 加载 |
| 连接电脑 | MTP 直通 `/sdcard`，adb 是免授权的 root shell |
| fastbootd | `getvar`、刷 `vendor_boot_a`、`reboot recovery`（bootloader 自己的 fastboot 在这台机器上什么都写不了） |
| 系统更新 | 安装页选 vivo 全量包，按官方逻辑写入另一槽；升级/平刷保留数据、降级清数据；自动把 Skyward 注入新版原厂 `vendor_boot`（Android 14 与 15 都验证过） |
| 振动 | 强度可调（`/sys/class/leds/vibrator` 的 gain），滑条拖动和点按都有反馈 |
| 重启页 | 不列 EDL——联发科没有高通那个 9008 |

上游 Skyward 其余的功能——双系统、直接刷 super 与其中的逻辑分区、在线更新、
备份与恢复、内置文件管理、终端、清空数据、替换原厂 recovery——**在这台机器上还没有逐项验证**。
它们和上面这些共用同一套界面与文件系统代码，能不能跑通要一件件试；试过的结果会补进这张表
和 [docs/PD2314-iQOO-Z8.md](docs/PD2314-iQOO-Z8.md)。

这条分支已经跟上上游 Skyward 0.6.1（清空数据的多种选择、备份命名、文本编辑器、日志导出、
adb 与 WLAN 开关跨重启保留等）。这些是上游的功能，在这台机器上同样属于上面说的未逐项验证。
WLAN 密码的跨重启保留改用了上游的 `/metadata/skyward/networks.json`，取代了本分支原先写在
`persist` 里的文件，这条新路径还没有在这台机器上试过。

## 支持的机型

| 机型 | 代号 | 测试的系统版本 |
| --- | --- | --- |
| iQOO Z8 | `pd2314` | PD2314_A_14.1.16.0.W10.V000L1（Android 14）<br>PD2314C_A_15.2.18.0 / 15.2.19.1.W10（Android 15） |

iQOO Z8 是这条分支的来源：data 分区在 recovery 里能解开，屏幕锁由 Trustonic 的 TEE 校验，而不是 AOSP 那套软件实现。这台联发科机器没有自己的 recovery 分区、把 recovery 的 ramdisk 放在 `vendor_boot` 里，为它做的改动记在 [docs/PD2314-iQOO-Z8.md](docs/PD2314-iQOO-Z8.md)。

## 安装 Skyward

Skyward 需要已解锁的 bootloader。这台机器没有 recovery 分区——原厂 recovery 的 ramdisk 在 `vendor_boot` 里，所以镜像要自己打、自己刷，步骤见 [docs/PD2314-iQOO-Z8.md](docs/PD2314-iQOO-Z8.md) 的“刷入”一节：用 `tools/pd2314/` 下的两个脚本从原厂 `vendor_boot` 打出镜像，进 **fastbootd**（不是 bootloader），刷 `vendor_boot_a`，然后重启两次。

```sh
adb reboot fastboot
fastboot getvar is-userspace      # 应为 yes
fastboot flash vendor_boot_a out/skyward-pd2314.img
fastboot reboot
```

之后连接 WLAN，就可以在“设置”的“Skyward 更新”页面更新到最新版本，也可以在 Skyward 自己的“安装”页面安装解压出来的新版镜像。系统更新覆盖 `vendor_boot` 时，Skyward 会以新版原厂 `vendor_boot` 为底把自己的 ramdisk 注入进去（包括删掉 `vr.ko` 探针、补齐 Android 15 的 gatekeeper 适配），而不是把旧镜像整份写回，所以跨 Android 大版本后新槽仍能进 Skyward。要实现双槽同步（旧槽保持最新、可回退），见下面的说明。

Skyward 中的 adb 是 root shell，手机上无需授权：手机处于 recovery 的时候，任何人拿到手机和数据线都能访问其中的存储。在“设置”中关闭 **adb 调试** 之后，adb 不再开启，重新启动后仍然保持关闭，直到再次开启；`adb sideload`、文件传输和 fastboot 在关闭之后照常使用。

## 系统更新与双槽同步

升级/平刷（同版本重装）保留数据，降级才清数据。安装引擎写入新版原厂 `vendor_boot` 后，Skyward 会把自身注入其中；默认不刷写改过的 lk，也不清 `seccfg`（清了会回锁不开机）。

Skyward 只写另一槽，升级后旧槽仍是旧版本且会被 bootloader 标成不可启动；原厂 vota 无法从 Skyward 触发。已验证的双槽同步做法：新槽启动成功后，再进入一次 Skyward，选同一个更新包平刷到旧槽（同版本保留数据，并自动注入旧槽的 `vendor_boot`），重启验证旧槽能开机即可。完整步骤与注意事项见 [docs/PD2314-iQOO-Z8.md](docs/PD2314-iQOO-Z8.md) 的“系统更新与双槽同步”一节。

## 双系统的工作方式

> 这一段说明的是上游 Skyward 的实现，**这台机器上还没有验证过**——它用的是上面功能表里「未逐项验证」的部分。

Skyward 可以在手机自身分区中的系统旁边安装第二系统，主系统是 HyperOS 或者第三方 ROM 都可以，并在首页的“双系统”中切换。第二系统的根文件系统是 data 分区中的一个文件，文件系统不能移动或删除它，Skyward 直接通过分区读写其中的内容；两个系统的启动镜像保存在另一个这样的文件中。切换系统只改写下次启动槽位的 boot 和 init_boot 分区，每一步都先记录在 /metadata 中，切换过程中断电的话，Skyward 下次启动时会完成这次切换。vendor_boot、dtbo、recovery、vbmeta、固件和 super 都保持不变，第二系统使用主系统的 vendor_boot 和 dtbo 启动。

其他操作写入启动分区之前，Skyward 会先把主系统的启动镜像写回：安装、切换启动槽位、fastboot、恢复出厂设置，以及备份或恢复启动分区。系统更新尚未合并的时候，暂不切换到第二系统；备份 data 分区的时候不包含第二系统。

第二系统的安装包是 zip 文件，和其他安装包一样在“安装”页面安装：

| 文件 | 内容 |
| --- | --- |
| `system.toml` | `id`、`name`、`version` 和 `filesystem`；`init` 是根文件系统中第一个运行的程序，默认为 `/sbin/init`；`minimum` 是根文件系统至少需要的空间，单位为字节 |
| `boot.img` | bootloader 启动的内核 |
| `rootfs.img` | 根文件系统的镜像，格式为 `filesystem` 指定的文件系统 |
| `init_boot.img` | 只有自带第一阶段 ramdisk 的系统需要 |

没有自带 init_boot 镜像的系统，从 Skyward 生成的 init_boot 镜像启动。其中的程序按照主系统第一阶段的方式加载第一阶段的内核模块，包括模块之间的软依赖和内核命令行中给模块的参数，然后在 data 分区中找到根文件系统，挂载之后运行其中的 `init`。启动过程中出现任何错误，这个程序都会进入 Skyward，和主系统启动失败时进入 recovery 一样：它在 misc 中留下原因，把当前槽位 recovery 分区中的 ramdisk 按照 bootloader 启动 recovery 时内核解包的方式解包到自己的 ramdisk 上，然后交给 Skyward 的第一个程序运行，所以无论 bootloader 怎样处理重启，都能进入 Skyward。Skyward 显示原因；用户在“双系统”中切换之前，下次启动的仍是第二系统。启动长时间没有进展时，这个程序改为重启到 recovery；交给第二系统之前手机重启的话，下次启动时它会在 misc 中看到同样的请求，先进入 Skyward。两种方式都无法进入 Skyward 时，手机停留在出错的地方，不会反复启动同一个系统。自带第一阶段 ramdisk 的系统可以运行 Skyward 放在 `/skyward/map` 的程序，它把根文件系统映射为块设备，并输出设备节点的路径。每次切换到第二系统，Skyward 都用自己带的程序写入第二系统的 init_boot 镜像，所以更新 Skyward 以后，第二系统也用新的程序启动。

正在运行的系统也可以请求切换：在 misc 中写入 `boot-recovery` 和 `--switch_system=installed`，或者 `--switch_system=` 加上第二系统的 `id`，然后重启到 recovery。bootloader 仍然启动这个槽位的话（小米 13 Ultra 连着 USB 线时可能这样），Skyward 的程序会在下次启动时在 misc 中看到这个请求，先进入 Skyward。

## 构建

Skyward 使用 `rust-toolchain.toml` 指定版本的 Rust 和它的 `aarch64-linux-android` 目标、Android NDK r29 和 [cargo-ndk](https://github.com/bbqsrc/cargo-ndk) 构建。recovery 服务针对手机构建，打包工具针对电脑构建：

```sh
cargo ndk -t arm64-v8a --platform 30 build --release -p skyward
cargo build --release -p skyward-pack
```

第二系统启动时运行的第一个程序在任何动态库可用之前运行，因此构建为静态程序：

```sh
RUSTFLAGS="-C target-feature=+crt-static" cargo ndk -t arm64-v8a --platform 30 build --release -p skyward-system-init --target-dir target/system-init
```

打包工具从小米服务器上这个版本的完整更新包中取出原厂 recovery 分区，只读取这个分区所在的部分，并且按照设备配置文件核对 SHA-256：

> 本分支只做 iQOO Z8。这台机器没有 recovery 分区、`skyward-pack` 也不能在 Windows 上交叉编译，所以它的镜像不走下面这套 `skyward-pack` 流程，而是用 `tools/pd2314/` 下的两个脚本，见 [docs/PD2314-iQOO-Z8.md](docs/PD2314-iQOO-Z8.md)。下面的命令是上游通用的打包说明，示例机型仍然是小米（nezha）。

```sh
target/release/skyward-pack stock --config devices/nezha.toml --out target/stock/nezha/recovery.img
```

然后在它的基础上构建镜像：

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

测试和代码检查在电脑上运行；只在手机上运行的代码按照手机目标检查：

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo ndk -t arm64-v8a --platform 30 clippy --workspace --all-targets -- -D warnings
```

名称以 `on_the_phone` 开头的测试会创建文件系统、挂载分区、设置加密密钥，这些操作只有手机能够完成。把一台已经进入 Skyward、数据分区已经打开的手机通过 adb 连接到电脑，`cargo ndk` 会把每个测试程序推送到手机上运行，测试逐个执行：

```sh
cargo ndk -t arm64-v8a --platform 30 test -p skyward -p skyward-block -p skyward-files -p skyward-install -p skyward-mtp -p skyward-vab on_the_phone -- --test-threads=1
```

`skyward-preview` 无需手机，在电脑上把页面绘制成 PNG 文件：每个页面完整绘制成长截图的样子，覆盖它可能处于的各种状态，另外还有触摸和动画过程中某些时刻的屏幕。`--lang` 按照地区代码选择语言，例如 `en` 或者 `zh-TW`：

```sh
cargo run --release -p skyward-preview -- target/preview --lang en
```

### 翻译

每种语言的文字是 `crates/skyward-ui/locales` 里的一个文件，以地区代码命名，例如 `tr.toml`、`pt-BR.toml`。`en.toml` 是参照文件，每条文字上方的注释说明它显示在哪里。构建时会读取全部文件，缺少某条文字，或者花括号里的名称和英文不一致，构建就会停止。

修正翻译时，直接修改对应语言文件里的文字。用 `skyward-preview --lang` 把页面按这种语言绘制出来检查效果：每绘制完一个页面，它会列出这个页面上显示不下的文字：`cut short in` 是以省略号结尾的文字，`set at 80% in` 是为了放进按键、按钮或滑动条而缩小了字号的文字，`past the edge in` 是超出屏幕的文字，`overlap in` 是互相重叠的两段文字。

## 许可证

[AGPL-3.0-or-later](LICENSE)
