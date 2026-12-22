# Files shipped for the Redmi K40 Pro (`haydn`)

- `modules/` — the kernel modules the recovery loads, taken from the same `OS1.0.15.0.UKKCNXM`
  build as its kernel and packed into the ramdisk (`/skyward/modules`), so the image does not depend
  on the modules on the phone's vendor partitions: the display (`msm_drm`), the Focaltech touch
  driver (GPL-2.0, patched to skip the firmware upgrade the stock one repeats at every start), the
  Xiaomi touch layer, the charger, the flash LED's two drivers, exFAT and the WLAN stack (`cnss2`,
  `qca_cld3_wlan`, `qca_cld3_qca6390`, with the firmware services and `hwid`, `mi_cnss_statistic`
  they depend on). `modules.dep` lists their dependencies. The touch driver is the patched copy.
- `tools/Magisk.apk` — Magisk Alpha 31.1 (31100), as released by
  [vvb2060/Magisk](https://github.com/vvb2060/Magisk) (GPL-3.0), unmodified. When Magisk is
  enabled on the install page, Skyward runs the `boot_patch.sh` and the libraries inside this
  archive to patch the boot image.
