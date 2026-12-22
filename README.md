![Skyward Recovery](assets/hero.jpg)

# Skyward · Redmi K40 Pro

English | [简体中文](README.zh-CN.md)

[![Latest release](https://img.shields.io/github/v/release/40120332/skyward-haydn?label=release)](https://github.com/40120332/skyward-haydn/releases)
[![License](https://img.shields.io/github/license/40120332/skyward-haydn)](LICENSE)

[Skyward](https://github.com/kirklin/skyward) is an Android recovery written in
Rust from scratch. This fork is an unofficial port of it to the **Redmi K40
Pro**, and it builds and publishes images for that phone alone.

> **Scope:** every image released here is packed for the Redmi K40 Pro
> (codename `haydn`). Do not flash it on another phone; fastboot does not check
> the codename. Upstream Skyward supports a different set of devices; use
> [the upstream repository](https://github.com/kirklin/skyward) for those.

<p align="center">
  <img src="assets/haydn-home.png" width="24%" alt="Home">
  <img src="assets/haydn-theme.png" width="24%" alt="Theme">
  <img src="assets/haydn-apps.png" width="24%" alt="Apps">
  <img src="assets/haydn-backup.png" width="24%" alt="Create a backup">
</p>

## The phone

| | |
| --- | --- |
| Model | Redmi K40 Pro |
| Codename | `haydn` |
| SoC | Snapdragon 888 5G (SM8350) |
| Display | 6.67-inch, 1080 × 2400, 440 dpi |
| Slots | A/B |
| Stock build | `OS1.0.15.0.UKKCNXM` |

The image is built on the boot partition from that stock build. The phone is
Virtual A/B and has no recovery partition: its recovery resources live in the
boot image, so the image is built on `boot` and flashed there. It has no
`init_boot` partition either, so dual boot is not available.

The image carries its own kernel and the kernel modules it uses — the display,
the touchscreen and Xiaomi's touch layer, the charger, the flash LED, exFAT and
the WLAN stack — inside its ramdisk, all from that same stock build. It loads
none of the phone's own modules, so the recovery only needs the phone to be a
Redmi K40 Pro: the system build installed on the phone, and its kernel, do not
matter.

## Features

Skyward upstream already provides a full recovery. This fork keeps those
features and adds the K40 Pro port and the features below.

### From upstream Skyward

These come from [Skyward](https://github.com/kirklin/skyward) 0.6.1 and are not
specific to this port:

- **Dual boot** a second system beside the installed one, and switch from the home page (not available on the Redmi K40 Pro: it has no `init_boot` partition).
- **Decrypt /data** with the screen lock.
- **Install packages** from internal storage, a USB drive or ADB. It takes A/B full OTA packages, flashable zips, partition images, sparse images and second systems. Install scripts get `7za`, `zstd`, `unzip -p`, `avbctl` and `resetprop`.
- **Connect to Wi-Fi networks**.
- **Update online**: system updates and Skyward's own releases.
- **Back up and restore** the system, apps, photos, the baseband and IMEI.
- **Browse files and open a root terminal** on the phone.
- **Connect over MTP, ADB and fastbootd**.
- **Wipe data** with every choice spelling out what it removes, and a factory reset that
  can keep internal storage or only the backups, the screen lock unchanged.
- **Replace the stock recovery**: handle the system's recovery requests and, with **Flash Skyward again** on, write Skyward back after a system update or a zip that overwrites the boot partition.
- **Reinstall a system** when super holds none.
- **Search**, advanced tools (mount partitions, fix SELinux contexts, check filesystems, export logs, read the system update state), and an About page with battery health and charge cycles.
- **Reboot and switch slots**: reboot to system, recovery, fastboot, bootloader or EDL, and switch the slot that starts next.
- **15 languages**, light and dark themes.

### Added by this fork

These are the changes this fork adds on top of upstream 0.6.1 (`fdabdfe`):

- **Redmi K40 Pro support** (`haydn`), with the device config and hardware bring-up described below.
- **Built-in Magisk patching**: the install page's **Patch Magisk back into boot after flashing a system** switch has Magisk patched back into boot whenever a system update or a flashable zip writes over it, using the Magisk Alpha 31.1 carried in the image; the config it writes is the one the official app writes. A boot image flashed with Magisk already in it keeps it.
- **Chinese pinyin input**: the keyboard switches to pinyin, takes several letters at a time and two-syllable words (`nihao` → 你好), shows the candidates above the keyboard, and Space takes the first candidate.
- **Home page and device info**: the model as the title, and the Xiaomi account's nickname and avatar on the device card.
- **Apps page**: each app's own name, APK zips read directly for huge archives, and `packages.xml` in the ABX format.
- **Root module management**: after /data is decrypted, turn Magisk, KernelSU and APatch modules on and off, mark them for removal, install one from a zip, or turn them all off when one keeps the system from starting. Module scripts find the programs they call.
- **Pull-down control centre**: pull down from the status bar on any page for switches for Wi-Fi (naming the network it is joined to), file transfer (MTP) and the dark theme, and sliders for brightness and vibration strength.
- **Remembered Wi-Fi networks**: optionally keep a network's password in `/metadata/skyward/wifi`; the Wi-Fi page's **Connect at startup** switch (on by default) joins the strongest remembered network at the next start.
- **Kept screen lock**: the decrypt page opens on start, returns to the page it came from, and can keep the screen lock in `/metadata/skyward/unlock` for the next starts.
- **This fork's releases**: the build and release workflow takes the stock boot image out of Xiaomi's full update package, packs the image on it, and publishes it here; Skyward's updater looks for this fork's newest release.

### The Redmi K40 Pro port

| Part | What this port does |
| --- | --- |
| Display | 6.67-inch 1080 × 2400 AMOLED, maximum backlight 2047 (`qcom,mdss-dsi-bl-max-level` and the backlight's `max_brightness`). |
| Touch | Loads the Focaltech touch driver `focaltech_touch` and Xiaomi's touch layer `xiaomi_touch`. The image carries a patched touch driver that skips the firmware upgrade repeated at every start; the touch controller is kept awake so the first tap is not swallowed. |
| Haptics | Loads `qcom-hv-haptics`; the motor's frequency is read from `/sys/class/qcom-haptics/lra_frequency_hz`, strength range 0.25–0.75. |
| Wi-Fi | Brings up the Qualcomm QCA6490 (WCN6851) over `cnss2`; its firmware is on the `modem` partition, and the remembered network is joined at startup. |
| Keys and secure world | Gives `/dev/qseecom` to `system:drmrpc` with mode 0660, so the HIDL keymaster and the programs that talk to the secure world can run. |
| Baseband and EFS | Backs up `modemst1`, `modemst2`, `fsg`, `fsc` and `persist`; a backup of /data leaves out the secure-world and fingerprint folders. |
| System info | Reads the installed system's version from `ro.mi.os.version.incremental`. |
| Wipe | Wipes MIUI's log folders (`/data/miuilog`, `/data/vendor/diag` and more). |
| Stock recovery | The phone has no recovery partition; the recovery lives in the boot image, so the image is built on `boot` and flashed there. |

The full device configuration is in [`devices/haydn.toml`](devices/haydn.toml).

## Install

Skyward needs an unlocked bootloader. The image's kernel and modules are from
`OS1.0.15.0.UKKCNXM`. Release zips are named
`skyward-<version>-haydn-<stock>.zip`, where `<stock>` is the Xiaomi build
those were taken from.

Download the newest zip and `SHA256SUMS` from
[Releases](https://github.com/40120332/skyward-haydn/releases), then check
the download:

```sh
sha256sum --check SHA256SUMS
```

Unzip it and, with the phone in fastboot mode, flash the image to the boot
partition:

```sh
unzip skyward-*-haydn-*.zip
fastboot flash boot skyward-*-haydn-*.img
fastboot reboot recovery
```

The globs above assume one release zip is in the directory. If you keep
several, use the exact names from the release page.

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
over the boot partition puts Skyward back.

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

The packer takes the phone's stock boot partition out of the full update
package, checks its SHA-256, and packs the image on it:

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

`.github/workflows/haydn.yml` runs the checks and builds the Redmi K40 Pro
image on every push, taking the stock boot image out of Xiaomi's full update
package, then uploads the zip as an artifact. A tag `v*` whose name matches the
workspace version publishes a release; a manual run with **Publish the image
built as a release** ticked publishes the current version. Each release carries
the zip and `SHA256SUMS`, and Skyward's updater looks for the newest release
here.

### Translations

Each language is one TOML file in `crates/skyward-ui/locales`, named by its
locale. `en.toml` is the reference; the build stops on a missing text or a
different set of placeholders. Draw the pages in a language with
`skyward-preview --lang <locale>` to check that its texts fit.

## Notes

- This is an unofficial port, not affiliated with Xiaomi or the upstream
  Skyward project.
- The image's kernel and its modules are from `OS1.0.15.0.UKKCNXM`, and it
  reads none of the phone's own modules: a phone running another system build
  still boots it.
- Flashing the boot partition can brick the phone. Back up
  anything important first.
- The phone has no `init_boot` partition, so dual boot is not available.

## Credits

Skyward is written by Kirk Lin and contributors:
<https://github.com/kirklin/skyward>. This fork is based on
[venti1112/skyward-hummer](https://github.com/venti1112/skyward-hummer); the
Redmi K40 Pro port, device configuration and release workflow live in this fork
and were made by [hxl](https://github.com/40120332). The list of changes is in
[CHANGES.md](CHANGES.md), the provenance and licences in [FORK.md](FORK.md).

## License

[AGPL-3.0-or-later](LICENSE)
