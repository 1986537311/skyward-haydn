# Files shipped for the Redmi K40 Pro (`haydn`)

- `modules/focaltech_touch.ko` — the Focaltech touch driver of the phone's vendor kernel
  (GPL-2.0), patched so that it skips the firmware upgrade the stock driver repeats at every
  start. `modules.dep` is its one-line dependency list. Skyward loads this copy before the phone's
  own scripts load the copy on the vendor partition, so the recovery's touch does not wait for the
  upgrade.
- `tools/Magisk.apk` — Magisk Alpha 31.1 (31100), as released by
  [vvb2060/Magisk](https://github.com/vvb2060/Magisk) (GPL-3.0), unmodified. When Magisk is
  enabled on the install page, Skyward runs the `boot_patch.sh` and the libraries inside this
  archive to patch the boot image.
