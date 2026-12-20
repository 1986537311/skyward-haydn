# About this fork

This repository is Skyward for the Redmi K40 Pro / K40 Pro+ / Mi 11i / Mi 11X Pro (`haydn`), built
on two earlier projects:

- [kirklin/skyward](https://github.com/kirklin/skyward) — Skyward by Kirk Lin, the original work.
- [venti1112/skyward-hummer](https://github.com/venti1112/skyward-hummer) — venti1112's fork for
  the OnePlus Ace 5 Pro, whose history and changes are kept here.

The changes this fork adds are listed in [CHANGES.md](CHANGES.md). The images are published under
this repository's [Releases](../../releases); the recovery's update page reads them from here.

## License and attribution

Skyward is released under the GNU Affero General Public License, version 3 or later. The `LICENSE`
file is kept unchanged, every change in this fork is released under the same license, and no other
terms are added. Authorship stays with the people who wrote each commit, as git history records
it: Kirk Lin and the Skyward contributors for the original work, venti1112 for the hummer fork's
work, and this fork's contributors (`hxl`, `haydn-port`) for what is added here.

## Files this device ships

Two binaries from other projects are stored beside the `haydn` device file, the way upstream stores
the stock partitions it builds on:

- `devices/haydn/modules/focaltech_touch.ko` — the Focaltech touch driver of the phone's vendor
  kernel (GPL-2.0), patched by this fork so that it skips the firmware upgrade the stock driver
  repeats at every start, and shipped with a one-line `modules.dep`. Skyward loads it before the
  phone's own scripts load the vendor copy.
- `devices/haydn/tools/Magisk.apk` — Magisk Alpha 31.1 (31100), as released by
  [vvb2060/Magisk](https://github.com/vvb2060/Magisk) (GPL-3.0), unmodified. Skyward runs the
  `boot_patch.sh` inside it when Magisk is enabled on the install page.

The typefaces in `resources/fonts` are upstream's, with their licences as shipped there.

## Building for haydn

The procedure is the one under [Building](README.md#building), with this device file and the two
folders above. The stock partition is the phone's `boot` image, taken from the full update package
on Xiaomi's server by `skyward-pack stock`; nothing from the stock image is stored in the
repository.

```sh
cargo ndk -t arm64-v8a --platform 30 build --release --locked -p skyward
cargo ndk -t arm64-v8a --platform 30 build --release --locked -p skyward-system-init --target-dir target/system-init
cargo build --release --locked -p skyward-pack

target/release/skyward-pack stock --config devices/haydn.toml --out target/stock/haydn/boot.img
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
  --out target/skyward-haydn.img
```

The image is built on `boot` and flashed there, because this phone's recovery lives in the boot
partition:

```sh
fastboot flash boot target/skyward-haydn.img
fastboot reboot recovery
```

The workflow in `.github/workflows/haydn.yml` does the same on every push and publishes a tag as a
release.

## 中文

- 上游：[kirklin/skyward](https://github.com/kirklin/skyward)（Kirk Lin）
- 基于：[venti1112/skyward-hummer](https://github.com/venti1112/skyward-hummer)（一加 Ace 5 Pro 分支）
- 本分支：红米 K40 Pro / K40 Pro+ / 小米 11i / 小米 11X Pro（`haydn`），改动见 [CHANGES.md](CHANGES.md)。

许可证为 GNU AGPL-3.0-or-later：`LICENSE` 原样保留，本分支的全部改动以同一许可证发布，不附加其他条款。作者与日期以 git 历史为准（Kirk Lin 与 Skyward 贡献者、venti1112、本分支的 hxl 与 haydn-port）。

`devices/haydn/modules/focaltech_touch.ko` 是手机厂商内核的 Focaltech 触屏驱动（GPL-2.0），打补丁跳过每次开机重复的固件升级；`devices/haydn/tools/Magisk.apk` 是 [vvb2060/Magisk](https://github.com/vvb2060/Magisk) 发布的 Magisk Alpha 31.1 (31100)（GPL-3.0），未改动。
