![Skyward Recovery](assets/hero.jpg)

# Skyward · 红米 K40 Pro

[English](README.md) | 简体中文

[![最新版本](https://img.shields.io/github/v/release/40120332/skyward-haydn?label=release)](https://github.com/40120332/skyward-haydn/releases)
[![许可证](https://img.shields.io/github/license/40120332/skyward-haydn)](LICENSE)

[Skyward](https://github.com/kirklin/skyward) 是使用 Rust 从零编写的 Android recovery。本分支是它在**红米 K40 Pro**上的非官方移植，只为红米 K40 Pro 构建和发布镜像。

> **适用范围：** 这里发布的每个镜像都为红米 K40 Pro（代号 `haydn`）打包。不要刷到其他手机上；fastboot 不会检查代号。上游 Skyward 支持其他机型，请使用[上游仓库](https://github.com/kirklin/skyward)。

<p align="center">
  <img src="assets/haydn-home.png" width="24%" alt="首页">
  <img src="assets/haydn-theme.png" width="24%" alt="主题">
  <img src="assets/haydn-apps.png" width="24%" alt="应用管理">
  <img src="assets/haydn-backup.png" width="24%" alt="创建备份">
</p>

## 机型

| | |
| --- | --- |
| 机型 | 红米 K40 Pro |
| 代号 | `haydn` |
| 平台 | 骁龙 888 5G（SM8350） |
| 屏幕 | 6.67 英寸，1080 × 2400，440 dpi |
| 槽位 | A/B |
| 原厂版本 | `OS1.0.15.0.UKKCNXM` |

镜像以该版本的原厂 boot 分区为基础打包。这台手机是 Virtual A/B，没有 recovery 分区，recovery 资源放在 boot 镜像里，所以镜像构建在 boot 分区上，也刷入 `boot`。它也没有 `init_boot` 分区，不能使用双系统。

镜像自带内核，也自带它要用的内核模块——显示、触摸屏和小米的触摸层、充电、闪光灯、exFAT 和 WLAN 全套——都放在镜像的 ramdisk 里，全部来自同一个原厂版本。它不加载手机自己分区里的任何模块，所以只要手机是红米 K40 Pro 就能用，手机上装的系统版本和内核都无所谓。

## 功能

上游 Skyward 已经提供了完整的 recovery。本分支保留这些功能，并加上红米 K40 Pro 的移植和本分支自己的功能。

### 上游 Skyward 的功能

这些功能来自 [Skyward](https://github.com/kirklin/skyward) 0.6.1，不是本移植特有的：

- **双系统**：在已装系统旁边安装第二系统，在首页切换（红米 K40 Pro 没有 `init_boot` 分区，双系统不可用）。
- **解密 data 分区**：用锁屏密码解密。
- **安装各种包**：从内部存储、U 盘或 ADB 安装 A/B 完整更新包、刷机包、分区镜像、sparse 镜像和第二系统。安装脚本可以使用 `7za`、`zstd`、`unzip -p`、`avbctl` 和 `resetprop`。
- **连接 WLAN**：连接 Wi-Fi 网络。
- **在线更新**：系统更新和 Skyward 自身的更新都可以在线完成。
- **备份与恢复**：备份系统、应用、照片、基带和 IMEI。
- **文件管理和 root 终端**：直接在手机上操作。
- **连接电脑**：支持 MTP、ADB 和 fastbootd。
- **清除数据**：每一项都写明会清除什么；恢复出厂设置可以选择保留内部存储或只保留备份，锁屏保持不变。
- **替换原厂 recovery**：处理系统发来的 recovery 请求；打开「自动重新刷入 Skyward」后，系统更新或刷机包覆盖 boot 分区时会自动刷回。
- **没有系统时重装**：super 中没有系统时也能装回一个系统。
- **搜索**、高级工具（挂载分区、修复 SELinux 上下文、检查文件系统、导出日志、查看系统更新状态），以及显示电池健康和充电循环的「关于本机」。
- **重启和切换槽位**：重启到系统、recovery、fastboot、bootloader 或 EDL，切换下次启动的槽位。
- **15 种语言**、浅色/深色主题。

### 本分支外加的功能

这些是本分支在上游 0.6.1（`fdabdfe`）之后的提交中增加的功能：

- **红米 K40 Pro 支持**（`haydn`），设备配置和硬件适配见下表。
- **内置 Magisk 修补**：安装页的「刷入系统后自动修补面具」开关，会在系统更新或刷机包覆盖 boot 时把 Magisk 修补回 boot；修补使用随镜像携带的 Magisk Alpha 31.1，打出的注释文件与官方 app 修补的一致。刷入带面具的 boot 镜像时也会保留它。
- **中文拼音输入法**：键盘上可以切到拼音，连打和两音节词组（如 `nihao` → 你好），候选栏显示在键盘上方，空格取第一个候选。
- **首页与设备信息**：机型作标题，设备卡片显示小米账号的昵称和头像。
- **应用管理**：显示应用自己的名称，直接读大 APK 的 zip，能读 ABX 格式的 `packages.xml`。
- **root 模块管理**：解密 data 后，启用、停用、标记移除 Magisk、KernelSU 和 APatch 的模块，从 zip 安装模块，或在模块导致系统开不了机时全部停用。模块脚本能找到它调用的程序。
- **下拉控制中心**：在任意页面从状态栏下拉，快速开关 Wi-Fi（已连接时显示网络名）、文件传输（MTP）和深色模式，并调节屏幕亮度与振动强度。
- **记住 WLAN 密码**：可以把网络密码保存在 `/metadata/skyward/wifi`；WLAN 页面的「开机自动连接」开关（默认打开）在有保存的密码时，于下次启动连接信号最强的已保存网络。
- **保留锁屏密码**：解密页在启动时出现，解密后回到原来的页面，并可以把锁屏密码保存在 `/metadata/skyward/unlock`，下次启动自动解密。
- **本分支自己的发布流程**：构建和发布工作流从小米官方完整包里取出原厂 boot 镜像，据此打包本分支的镜像，在本分支发布，Skyward 的更新器会查找本分支的最新版本。

### 红米 K40 Pro 的移植

| 部件 | 移植内容 |
| --- | --- |
| 屏幕 | 6.67 英寸 1080 × 2400 AMOLED，背光最大值 2047（`qcom,mdss-dsi-bl-max-level` 和背光的 `max_brightness`）。 |
| 触摸 | 加载 Focaltech 触屏驱动 `focaltech_touch` 和小米的触摸层 `xiaomi_touch`。随镜像携带打了补丁的触屏驱动，跳过开机时重复的固件升级；触控控制器保持唤醒，第一次点按不会被吃掉。 |
| 振动 | 加载 `qcom-hv-haptics`，通过 `/sys/class/qcom-haptics/lra_frequency_hz` 读取马达频率，力度范围 0.25–0.75。 |
| WLAN | 通过 `cnss2` 启动 Qualcomm QCA6490（WCN6851）；固件在 `modem` 分区，开机自动连接记住的网络。 |
| 密钥与安全世界 | 把 `/dev/qseecom` 以 0660 交给 `system:drmrpc`，HIDL Keymaster 和与安全世界打交道的程序才能运行。 |
| 基带与 EFS | 备份 `modemst1`、`modemst2`、`fsg`、`fsc`、`persist`；备份 data 时跳过安全世界和指纹的目录。 |
| 系统信息 | 从 `ro.mi.os.version.incremental` 读取已安装系统的版本。 |
| 清除数据 | 清除 MIUI 的日志目录（`/data/miuilog`、`/data/vendor/diag` 等）。 |
| 原厂 recovery | 这台手机没有 recovery 分区，recovery 在 boot 镜像里；镜像构建在 boot 上并刷入 `boot`。 |

完整的设备配置在 [`devices/haydn.toml`](devices/haydn.toml)。

## 安装

需要先解锁 bootloader。发布包对应原厂版本 `OS1.0.15.0.UKKCNXM`。发布包的文件名是 `skyward-<版本>-haydn-<原厂版本>.zip`，其中 `<原厂版本>` 是镜像所基于的小米系统版本。

从 [Releases](https://github.com/40120332/skyward-haydn/releases) 下载最新的 zip 和 `SHA256SUMS`，然后校验下载：

```sh
sha256sum --check SHA256SUMS
```

解压，并在手机处于 fastboot 模式时，把镜像刷入 boot 分区：

```sh
unzip skyward-*-haydn-*.zip
fastboot flash boot skyward-*-haydn-*.img
fastboot reboot recovery
```

上面的通配符假设目录里只有一个发布包。如果保留了多个版本，请使用发布页上的完整文件名。

data 分区加密时，第一次启动会停在解密页。可以勾选记住密码，密码保存在 `/metadata/skyward/unlock`，仅 root 可读。

> **ADB 是无授权 root shell。** 手机处于 Skyward 时，任何人拿到手机和数据线都能访问存储。请不要在 recovery 中无人看管手机。在**设置**中关闭 **adb 调试** 后，重启也保持关闭；`adb sideload`、文件传输和 fastboot 仍然可用。

## 更新

Skyward 检查的是**本分支**的 Releases，而不是上游的。连接 WLAN，打开**设置 → Skyward 更新**，安装最新版本。也可以在**安装**页面安装解压后的镜像。

打开**自动重新刷入 Skyward** 后，系统更新或刷机包覆盖 boot 分区时，Skyward 会把自己刷回去。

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

打包工具从完整更新包里取出这台手机的原厂 boot 分区，核对它的 SHA-256，然后据此打包镜像：

```sh
target/release/skyward-pack stock --config devices/haydn.toml --out target/stock/haydn/boot.img

mkdir -p out
target/release/skyward-pack recovery \
  --stock target/stock/haydn/boot.img \
  --binary target/aarch64-linux-android/release/skyward \
  --system-init target/system-init/aarch64-linux-android/release/system-init \
  --config devices/haydn.toml \
  --font resources/fonts/MiSansVF.ttf \
  --mono resources/fonts/KirkMono-Regular.ttf \
  --mono-license resources/fonts/KirkMono-OFL.txt \
  --modules devices/haydn/modules \
  --tools devices/haydn/tools \
  --out out/skyward-haydn.img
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

`.github/workflows/haydn.yml` 在每次推送时完成代码检查、测试和构建，并从小米官方完整包里取出原厂 boot 镜像来打包，把 zip 作为 artifact 上传。`v*` 标签与工作区版本一致时发布 Release；手动运行并勾选 **Publish the image built as a release** 时发布当前版本。每个 Release 都带有 zip 和 `SHA256SUMS`，Skyward 的更新器会在这里查找最新版本。

### 翻译

每种语言的文字是 `crates/skyward-ui/locales` 中的一个 TOML 文件，以地区代码命名。`en.toml` 是参照文件；缺少文字或占位符不一致时，构建会停止。用 `skyward-preview --lang <地区代码>` 绘制对应语言的页面，检查文字是否放得下。

## 说明

- 这是非官方移植，与小米和上游 Skyward 项目都没有隶属关系。
- 镜像的内核和模块来自 `OS1.0.15.0.UKKCNXM`，但不读手机自己的模块：装其他系统版本的手机照样能启动它。
- 刷入 boot 可能导致手机变砖。请先备份重要数据。
- 这台手机没有 `init_boot` 分区，双系统不可用。

## 致谢

Skyward 由 Kirk Lin 和贡献者编写：<https://github.com/kirklin/skyward>。本分支基于 [venti1112/skyward-hummer](https://github.com/venti1112/skyward-hummer)；红米 K40 Pro 的移植、设备配置和发布流程在本分支中，由 [hxl](https://github.com/40120332) 完成。改动清单见 [CHANGES.md](CHANGES.md)，来源与许可见 [FORK.md](FORK.md)。

## 许可证

[AGPL-3.0-or-later](LICENSE)
