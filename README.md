![Skyward Recovery](assets/hero.jpg)

# Skyward for OnePlus Ace 5 Pro

English | [简体中文](README.zh-CN.md)

[![Latest release](https://img.shields.io/github/v/release/venti1112/skyward-hummer?label=release)](https://github.com/venti1112/skyward-hummer/releases)
[![License](https://img.shields.io/github/license/venti1112/skyward-hummer)](LICENSE)

[Skyward](https://github.com/kirklin/skyward) is an Android recovery written in
Rust from scratch. This fork is an unofficial port of it to the **OnePlus
Ace 5 Pro**, and it builds and publishes images for that phone alone.

> **Scope:** every image released here is packed for the OnePlus Ace 5 Pro
> (codename `hummer`, model PKR110). Do not flash it on another phone; fastboot
> does not check the codename. Upstream Skyward supports a different set of
> devices; use [the upstream repository](https://github.com/kirklin/skyward) for
> those.

<p align="center">
  <img src="assets/home.png" width="30%" alt="Home">
  <img src="assets/settings-dark.png" width="30%" alt="Settings in dark mode">
  <img src="assets/time-zone.png" width="30%" alt="Time zone">
</p>

## The phone

| | |
| --- | --- |
| Model | OnePlus Ace 5 Pro (PKR110) |
| Codename | `hummer` |
| SoC | Snapdragon 8 Elite |
| Display | 6.78-inch, 1264 × 2780, 560 dpi |
| Slots | A/B |
| Stock build | `PKR110_17.0.0.102(CN01)` |

The image is built on the recovery partition from that stock build. OnePlus
does not publish a full package at an address the packer can read, so the
partition is kept in [`stock/hummer`](stock/hummer) and every build starts
from there.

## Features

Skyward upstream already provides a full recovery. This fork keeps those
features and adds the Ace 5 Pro port and the features below.

### From upstream Skyward

These come from [Skyward](https://github.com/kirklin/skyward) 0.6.1 and are not
specific to this port:

- **Dual boot** a second system beside the installed one, and switch from the home page.
- **Decrypt /data** with the screen lock.
- **Install packages** from internal storage, a USB drive or ADB. It takes A/B full OTA packages, flashable zips, partition images, sparse images and second systems. Install scripts get `7za`, `zstd`, `unzip -p`, `avbctl` and `resetprop`.
- **Connect to Wi-Fi networks**.
- **Update online**: system updates and Skyward's own releases.
- **Back up and restore** the system, apps, photos, the baseband and IMEI.
- **Browse files and open a root terminal** on the phone.
- **Connect over MTP, ADB and fastbootd**.
- **Wipe data** with every choice spelling out what it removes, and a factory reset that
  can keep internal storage or only the backups, the screen lock unchanged.
- **Replace the stock recovery**: handle the system's recovery requests and, with **Flash Skyward again** on, write Skyward back after a system update or a zip that overwrites the recovery partitions.
- **Reinstall a system** when super holds none.
- **Search**, advanced tools (mount partitions, fix SELinux contexts, check filesystems, export logs, read the system update state), and an About page with battery health and charge cycles.
- **Reboot and switch slots**: reboot to system, recovery, fastboot, bootloader or EDL, and switch the slot that starts next.
- **15 languages**, light and dark themes.

### Added by this fork

These are the changes this fork adds on top of upstream 0.6.1 (`fdabdfe`):

- **OnePlus Ace 5 Pro support** (`hummer`, PKR110), with the device config and hardware bring-up described below.
- **Virtual SD card support for the multi-system toolbox**: mounts the shared `rannki` partition the toolbox keeps in the phone's own storage (at `/rannkiSD` in recovery); packages/modules can be picked from the card, backups can be saved to it, and it is exposed as a second storage over MTP. No entries appear when the partition is absent.
- **Root module management**: after /data is decrypted, turn Magisk, KernelSU and APatch modules on and off, mark them for removal, install one from a zip, or turn them all off when one keeps the system from starting. Module scripts find the programs they call.
- **Pull-down control centre**: pull down from the status bar on any page for switches for Wi-Fi (naming the network it is joined to), file transfer (MTP) and the dark theme, and sliders for brightness and vibration strength; how far and how fast the pull was decides whether it stays open.
- **Remembered Wi-Fi networks**: optionally keep a network's password in `/metadata/skyward/wifi`; the Wi-Fi page's **Connect at startup** switch (on by default) joins the strongest remembered network at the next start, only where a password is kept. Forgetting a network takes its saved password with it, and the Security section removes every remembered network.
- **Kept screen lock**: the decrypt page opens on start, returns to the page it came from, and can keep the screen lock in `/metadata/skyward/unlock` for the next starts; the Security section removes it.
- **This fork's releases**: the build and release workflow packs the image on the stock recovery in `stock/hummer`, publishes it here, and Skyward's updater looks for this fork's newest release.

### The Ace 5 Pro port

| Part | What this port does |
| --- | --- |
| Display | Sets the panel's normal maximum brightness from OPPO's `oplus,dsi-bl-normal-max-level` property, with the 1264 × 2780 panel and its rounded corners described in the device config. |
| Touch | Loads `oplus_bsp_synaptics_tcm2` for the Synaptics S3910; the vendor's touch daemon is not needed. |
| Haptics | Loads `qcom-hv-haptics` from `vendor_dlkm` and reads the motor's period (5882 µs) from the device tree until calibration runs. |
| Wi-Fi | Brings up Qualcomm Peach over PCIe (`qca_cld3_peach_v2` and `rfkill`), loads its firmware from the `modem` partition, and joins the remembered network at startup. |
| NFC / secure element | Loads `nxp-nci` and gives `/dev/nq-nci` to `nfc:nfc` with mode 0660, so the secure element service can register. |
| Battery | Starts the ADSP after mounting `modem`; its PMIC GLINK services let OPPO's charger driver register the gauge, so the pages show the battery's level and temperature, in recovery and fastbootd. |
| Keys and calibration | Mounts `persist`, where the secure world keeps key-service files, the WLAN MAC address and fingerprint calibration. |
| Thermals | Runs `/vendor/bin/init.kernel.post_boot.sh` to hand the CPU clusters to WALT, allow idle CPUs to power down and set the memory bus. |
| Stock recovery | Disables OPPO's `phoenix_recovery`, which would restart the phone after half an hour and lose the boot request in `misc`. |
| System info | Reads OPPO's build ID from the root of its partition, where init reads it, so the About page shows the installed system's version. |
| Backup and wipe | Backs up OPPO's baseband/EFS partitions (`modemst1`, `modemst2`, `fsg`, `fsc`, `persist`) and leaves the secure-world folders in /data out; wipes OPPO's log folders. |

The full device configuration is in [`devices/hummer.toml`](devices/hummer.toml).

## Install

Skyward needs an unlocked bootloader. The release is packed for
`PKR110_17.0.0.102(CN01)`. Release zips are named
`skyward-<version>-hummer-<stock>.zip`, where `<stock>` is the OnePlus build
the image is packed on.

Download the newest zip and `SHA256SUMS` from
[Releases](https://github.com/venti1112/skyward-hummer/releases), then check
the download:

```sh
sha256sum --check SHA256SUMS
```

Unzip it and, with the phone in fastbootd mode, flash the image to both
recovery slots:

```sh
unzip skyward-*-hummer-*.zip
fastboot flash recovery_a skyward-*-hummer-*.img
fastboot flash recovery_b skyward-*-hummer-*.img
fastboot reboot recovery
```

The globs above assume one release zip is in the directory. If you keep
several, use the exact names from the release page; the image name contains
parentheses, so quote it in the shell.

When /data is encrypted, Skyward opens the decrypt page on first start. The
password can be remembered; it is kept in `/metadata/skyward/unlock`, readable
by root alone.

> **ADB is a root shell without authorization.** While the phone is in
> Skyward, anyone with the phone and a cable can reach its storage. Do not
> leave it unattended in recovery. **adb debugging** in Settings turns it
> off, and it stays off across restarts; `adb sideload`, file transfer and
> fastboot work either way.

## Updating

Skyward checks **this fork's** releases, not upstream's. Connect to
Wi-Fi, open **Settings → Skyward update**, and install the newest release. An
unzipped image can also be installed from **Install**.

With **Flash Skyward again** on, a system update or a flashable zip that writes
over the recovery partitions puts Skyward back.

## Dual boot

Skyward can install a second system beside the ColorOS or custom ROM already
in the phone's own partitions, and switch between them from **Dual boot** on
the home page. The second system's root is a file in /data that the filesystem
may neither move nor delete; the boot set not written into the boot partitions
is kept in another such file. A switch rewrites the boot and init_boot
partitions of the one slot the phone starts from, putting the boot set of the
system to start there and keeping the other's in the file first, so the slot
itself does not change; each step is recorded in /metadata first, so a switch
interrupted by a power loss is finished on the next start. vendor_boot, dtbo,
recovery, vbmeta, firmware and super stay as they are.

A second system is a zip:

| File | Contents |
| --- | --- |
| `system.toml` | `id`, `name`, `version` and `filesystem`; optional `init` (default `/sbin/init`) and `minimum` bytes |
| `boot.img` | The kernel the bootloader starts |
| `rootfs.img` | The root filesystem image |
| `init_boot.img` | Only for a system with its own first-stage ramdisk |

Without its own init_boot image, the second system starts from one Skyward
generates: it loads the installed system's first-stage kernel modules, finds
the root in /data, mounts it and runs `init`. If that fails, it falls back to
Skyward and leaves the reason in `misc`.

## Build

The build uses the Rust toolchain in `rust-toolchain.toml`, its
`aarch64-linux-android` target, Android NDK r29 and
[cargo-ndk](https://github.com/bbqsrc/cargo-ndk). Build the recovery service
for the phone and the packer for the computer:

```sh
cargo ndk -t arm64-v8a --platform 30 build --release -p skyward
cargo build --release -p skyward-pack
```

The second system's first program runs before any shared library is available,
so it is built as a static program:

```sh
RUSTFLAGS="-C target-feature=+crt-static" \
  cargo ndk -t arm64-v8a --platform 30 build --release \
  -p skyward-system-init --target-dir target/system-init
```

Unpack the stock recovery kept in `stock/hummer`, check it, and pack the
image:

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

Tests and lints:

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo ndk -t arm64-v8a --platform 30 clippy --workspace --all-targets -- -D warnings
```

`skyward-preview` renders the pages on the computer, without a phone:

```sh
cargo run --release -p skyward-preview -- target/preview --lang en
```

### Releases

`.github/workflows/hummer.yml` runs the checks and builds the Ace 5 Pro image
on every push, then uploads the zip as an artifact. A tag `v*` whose name
matches the workspace version publishes a release; a manual run with **Publish
the image built as a release** ticked publishes the current version. Each
release carries the zip and `SHA256SUMS`, and Skyward's updater looks for the
newest release here.

### Translations

Each language is one TOML file in `crates/skyward-ui/locales`, named by its
locale. `en.toml` is the reference; the build stops on a missing text or a
different set of placeholders. Draw the pages in a language with
`skyward-preview --lang <locale>` to check that its texts fit.

## Notes

- This is an unofficial port, not affiliated with OnePlus or the upstream
  Skyward project.
- The image is packed for `PKR110_17.0.0.102(CN01)`. A different stock build
  may need a new port, or at least a new stock recovery partition.
- Flashing a recovery can brick the phone. Back up
  anything important first.

## Credits

Skyward is written by Kirk Lin and contributors:
<https://github.com/kirklin/skyward>. The OnePlus Ace 5 Pro port, device
configuration and release workflow live in this fork and were made by
[venti1112](https://github.com/venti1112).

## License

[AGPL-3.0-or-later](LICENSE)
