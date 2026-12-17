![Skyward Recovery](assets/hero.jpg)

# Skyward · 一加 Ace 5 Pro

[English](README.md) | 简体中文

[![最新版本](https://img.shields.io/github/v/release/venti1112/skyward-hummer?label=release)](https://github.com/venti1112/skyward-hummer/releases)
[![许可证](https://img.shields.io/github/license/venti1112/skyward-hummer)](LICENSE)

[Skyward](https://github.com/kirklin/skyward) 是使用 Rust 从零编写的 Android recovery。本分支是它在**一加 Ace 5 Pro**上的非官方移植，只为一加 Ace 5 Pro 构建和发布镜像。

> **适用范围：** 这里发布的每个镜像都为一加 Ace 5 Pro（代号 `hummer`，型号 PKR110）打包。不要刷到其他手机上；fastboot 不会检查代号。上游 Skyward 支持其他机型，请使用[上游仓库](https://github.com/kirklin/skyward)。

<p align="center">
  <img src="assets/home.png" width="30%" alt="首页">
  <img src="assets/settings-dark.png" width="30%" alt="深色模式下的设置">
  <img src="assets/time-zone.png" width="30%" alt="时区">
</p>

## 机型

| | |
| --- | --- |
| 机型 | 一加 Ace 5 Pro（PKR110） |
| 代号 | `hummer` |
| 平台 | 骁龙 8 至尊版 |
| 屏幕 | 6.78 英寸，1264 × 2780，560 dpi |
| 槽位 | A/B |
| 原厂版本 | `PKR110_17.0.0.102(CN01)` |

镜像以该版本的原厂 recovery 分区为基础打包。一加没有在打包工具可读取的地址提供完整包，所以这个分区保存在 [`stock/hummer`](stock/hummer)，每次构建都从这里开始。

## 功能

上游 Skyward 已经提供了完整的 recovery。本分支保留这些功能，并加上一加 Ace 5 Pro 的移植和本分支自己的功能。

### 上游 Skyward 的功能

这些功能来自 [Skyward](https://github.com/kirklin/skyward) 0.6.1，不是本移植特有的：

- **双系统**：在已装系统旁边安装第二系统，在首页切换。
- **解密 data 分区**：用锁屏密码解密。
- **安装各种包**：从内部存储、U 盘或 ADB 安装 A/B 完整更新包、刷机包、分区镜像、sparse 镜像和第二系统。安装脚本可以使用 `7za`、`zstd`、`unzip -p`、`avbctl` 和 `resetprop`。
- **连接 WLAN**：连接 Wi-Fi 网络。
- **在线更新**：系统更新和 Skyward 自身的更新都可以在线完成。
- **备份与恢复**：备份系统、应用、照片、基带和 IMEI。
- **文件管理和 root 终端**：直接在手机上操作。
- **连接电脑**：支持 MTP、ADB 和 fastbootd。
- **清除数据**：每一项都写明会清除什么；恢复出厂设置可以选择保留内部存储或只保留备份，锁屏保持不变。
- **替换原厂 recovery**：处理系统发来的 recovery 请求；打开「自动重新刷入 Skyward」后，系统更新或刷机包覆盖 recovery 分区时会自动刷回。
- **没有系统时重装**：super 中没有系统时也能装回一个系统。
- **搜索**、高级工具（挂载分区、修复 SELinux 上下文、检查文件系统、导出日志、查看系统更新状态），以及显示电池健康和充电循环的「关于本机」。
- **重启和切换槽位**：重启到系统、recovery、fastboot、bootloader 或 EDL，切换下次启动的槽位。
- **15 种语言**、浅色/深色主题。

### 本分支外加的功能

这些是本分支在上游 0.6.1（`fdabdfe`）之后的提交中增加的功能：

- **一加 Ace 5 Pro 支持**（`hummer`，PKR110），设备配置和硬件适配见下表。
- **多系统工具箱虚拟 SD 卡支持**：挂载工具箱在手机自身分区划出的共享分区 `rannki`（recovery 内挂载到 `/rannkiSD`）；可从卡上选安装包/模块、把备份存到卡上，MTP 下作为第二个存储暴露。无此分区时不出现入口。
- **root 模块管理**：解密 data 后，启用、停用、标记移除 Magisk、KernelSU 和 APatch 的模块，从 zip 安装模块，或在模块导致系统开不了机时全部停用。模块脚本能找到它调用的程序。
- **下拉控制中心**：在任意页面从状态栏下拉，快速开关 Wi-Fi（已连接时显示网络名）、文件传输（MTP）和深色模式，并调节屏幕亮度与振动强度；松手时按拖动距离和速度决定展开还是收回。
- **记住 WLAN 密码**：可以把网络密码保存在 `/metadata/skyward/wifi`；WLAN 页面的「开机自动连接」开关（默认打开）在有保存的密码时，于下次启动连接信号最强的已保存网络。详情页「删除网络」会把该网络保存的密码一并删除，设置里的「安全」分区可以删除全部已保存网络。
- **保留锁屏密码**：解密页在启动时出现，解密后回到原来的页面，并可以把锁屏密码保存在 `/metadata/skyward/unlock`，下次启动自动解密；「安全」分区可以删除它。
- **本分支自己的发布流程**：构建和发布工作流以 `stock/hummer` 中的原厂 recovery 为基础打包镜像，在本分支发布，Skyward 的更新器会查找本分支的最新版本。

### 一加 Ace 5 Pro 的移植

| 部件 | 移植内容 |
| --- | --- |
| 屏幕 | 使用 OPPO 的 `oplus,dsi-bl-normal-max-level` 读取面板的正常最高亮度，设备配置中描述了 1264 × 2780 面板和圆角。 |
| 触摸 | 加载 `oplus_bsp_synaptics_tcm2`，驱动 Synaptics S3910；不需要原厂的触摸守护进程。 |
| 振动 | 从 `vendor_dlkm` 加载 `qcom-hv-haptics`；校准运行前，从设备树读取马达周期（5882 µs）。 |
| WLAN | 通过 PCIe 启动 Qualcomm Peach（`qca_cld3_peach_v2` 和 `rfkill`），从 `modem` 分区加载固件，启动时自动连接记住的网络。 |
| NFC / 安全元件 | 加载 `nxp-nci`，把 `/dev/nq-nci` 以 0660 交给 `nfc:nfc`，让安全元件服务能够注册。 |
| 电池 | 挂载 `modem` 后启动 ADSP；它的 PMIC GLINK 服务让 OPPO 的充电驱动注册电量计，recovery 和 fastbootd 中都能显示电量和温度。 |
| 密钥与校准 | 挂载 `persist`，安全世界在这里保存密钥服务所需的文件、WLAN MAC 地址和指纹校准数据。 |
| 温控 | 运行 `/vendor/bin/init.kernel.post_boot.sh`，把 CPU 集群交给 WALT，允许空闲 CPU 下电，并设置内存总线。 |
| 原厂 recovery | 禁用 OPPO 的 `phoenix_recovery`，否则它会在半小时后重启手机，并丢掉 `misc` 中的启动请求。 |
| 系统信息 | 从 OPPO 分区根目录读取 build ID（init 也是从这里读的），让「关于本机」显示已安装系统的版本。 |
| 备份和清除 | 备份 OPPO 的基带/EFS 分区（`modemst1`、`modemst2`、`fsg`、`fsc`、`persist`），备份 data 时跳过安全世界的目录；清除 OPPO 的日志目录。 |

完整的设备配置在 [`devices/hummer.toml`](devices/hummer.toml)。

## 安装

需要先解锁 bootloader。发布包对应原厂版本 `PKR110_17.0.0.102(CN01)`。发布包的文件名是 `skyward-<版本>-hummer-<原厂版本>.zip`，其中 `<原厂版本>` 是镜像所基于的一加系统版本。

从 [Releases](https://github.com/venti1112/skyward-hummer/releases) 下载最新的 zip 和 `SHA256SUMS`，然后校验下载：

```sh
sha256sum --check SHA256SUMS
```

解压，并在手机处于 fastbootd 模式时，把镜像刷入两个 recovery 槽位：

```sh
unzip skyward-*-hummer-*.zip
fastboot flash recovery_a skyward-*-hummer-*.img
fastboot flash recovery_b skyward-*-hummer-*.img
fastboot reboot recovery
```

上面的通配符假设目录里只有一个发布包。如果保留了多个版本，请使用发布页上的完整文件名；镜像文件名带括号，在 shell 中需要加引号。

data 分区加密时，第一次启动会停在解密页。可以勾选记住密码，密码保存在 `/metadata/skyward/unlock`，仅 root 可读。

> **ADB 是无授权 root shell。** 手机处于 Skyward 时，任何人拿到手机和数据线都能访问存储。请不要在 recovery 中无人看管手机。在**设置**中关闭 **adb 调试** 后，重启也保持关闭；`adb sideload`、文件传输和 fastboot 仍然可用。

## 更新

Skyward 检查的是**本分支**的 Releases，而不是上游的。连接 WLAN，打开**设置 → Skyward 更新**，安装最新版本。也可以在**安装**页面安装解压后的镜像。

打开**自动重新刷入 Skyward** 后，系统更新或刷机包覆盖 recovery 分区时，Skyward 会把自己刷回去。

## 双系统

Skyward 可以在手机自身分区中已装的 ColorOS 或第三方 ROM 旁边安装第二系统，并在首页的**双系统**中切换。第二系统的根文件系统是 data 分区中的一个文件，文件系统不能移动或删除它；两个系统的启动镜像中，没写进 boot 分区的那套保存在另一个这样的文件里。切换系统只改写一个槽位，也就是当前启动的这个槽位的 boot 和 init_boot 分区：把要启动的系统那套写进去，另一套先存回文件，槽位本身不因切换而改变。每一步都先记录在 `/metadata` 中，切换过程中断电的话，下次启动会完成这次切换。vendor_boot、dtbo、recovery、vbmeta、固件和 super 都保持不变。

第二系统是一个 zip：

| 文件 | 内容 |
| --- | --- |
| `system.toml` | `id`、`name`、`version`、`filesystem`，可选的 `init`（默认 `/sbin/init`）和 `minimum`（最少需要的字节数） |
| `boot.img` | bootloader 启动的内核 |
| `rootfs.img` | 根文件系统镜像 |
| `init_boot.img` | 只有自带第一阶段 ramdisk 的系统需要 |

没有自带 init_boot 镜像的系统，从 Skyward 生成的镜像启动：它按主系统第一阶段的方式加载内核模块，在 data 分区中找到根文件系统，挂载后运行 `init`。失败时会回到 Skyward，并把原因留在 `misc`。

## 构建

构建使用 `rust-toolchain.toml` 指定的 Rust 工具链、它的 `aarch64-linux-android` 目标、Android NDK r29 和 [cargo-ndk](https://github.com/bbqsrc/cargo-ndk)。recovery 服务针对手机构建，打包工具针对电脑构建：

```sh
cargo ndk -t arm64-v8a --platform 30 build --release -p skyward
cargo build --release -p skyward-pack
```

第二系统的第一个程序在任何动态库可用之前运行，因此构建为静态程序：

```sh
RUSTFLAGS="-C target-feature=+crt-static" \
  cargo ndk -t arm64-v8a --platform 30 build --release \
  -p skyward-system-init --target-dir target/system-init
```

解压 `stock/hummer` 中保存的原厂 recovery，校验后打包镜像：

```sh
cd stock/hummer
zstd -d -f recovery.img.zst -o recovery.img
sha256sum --check recovery.img.sha256
cd ../..

mkdir -p out
target/release/skyward-pack recovery \
  --stock stock/hummer/recovery.img \
  --binary target/aarch64-linux-android/release/skyward \
  --system-init target/system-init/aarch64-linux-android/release/system-init \
  --config devices/hummer.toml \
  --font resources/fonts/MiSansVF.ttf \
  --mono resources/fonts/KirkMono-Regular.ttf \
  --mono-license resources/fonts/KirkMono-OFL.txt \
  --out out/skyward-hummer.img
```

测试和代码检查：

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo ndk -t arm64-v8a --platform 30 clippy --workspace --all-targets -- -D warnings
```

`skyward-preview` 在电脑上绘制页面，不需要手机：

```sh
cargo run --release -p skyward-preview -- target/preview --lang en
```

### 发布

`.github/workflows/hummer.yml` 在每次推送时完成代码检查、测试和构建，并把 zip 作为 artifact 上传。`v*` 标签与工作区版本一致时发布 Release；手动运行并勾选 **Publish the image built as a release** 时发布当前版本。每个 Release 都带有 zip 和 `SHA256SUMS`，Skyward 的更新器会在这里查找最新版本。

### 翻译

每种语言的文字是 `crates/skyward-ui/locales` 中的一个 TOML 文件，以地区代码命名。`en.toml` 是参照文件；缺少文字或占位符不一致时，构建会停止。用 `skyward-preview --lang <地区代码>` 绘制对应语言的页面，检查文字是否放得下。

## 说明

- 这是非官方移植，与一加和上游 Skyward 项目都没有隶属关系。
- 镜像基于 `PKR110_17.0.0.102(CN01)` 打包。其他原厂版本可能需要重新移植，至少需要更换对应的原厂 recovery 分区。
- 刷入 recovery 可能导致手机变砖。请先备份重要数据。

## 致谢

Skyward 由 Kirk Lin 和贡献者编写：<https://github.com/kirklin/skyward>。一加 Ace 5 Pro 的移植、设备配置和发布流程在本分支中，由 [venti1112](https://github.com/venti1112) 完成。

## 许可证

[AGPL-3.0-or-later](LICENSE)
