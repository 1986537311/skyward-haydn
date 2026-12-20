# Changes in this fork

This fork is based on [kirklin/skyward](https://github.com/kirklin/skyward) (upstream, 0.6.1) and
[venti1112/skyward-hummer](https://github.com/venti1112/skyward-hummer). Commits by venti1112 are
the hummer fork's and are kept in git history; the commits below are what this fork adds, with the
date and author git records for each. Everything is under AGPL-3.0-or-later, as [LICENSE](LICENSE).

## haydn support
- 2026-12-18  merge: bring in the extended recovery features (root modules, control centre, auto-decrypt, remembered WLAN) on haydn  (b544862)
- 2026-12-18  feat(haydn): bring Skyward up on Redmi K40 Pro (haydn) with HIDL keys, data, and WLAN staging  (c9fbb9f)

## Further changes
- 2026-12-20  fix(pack): keep the ramdisk's shipped module and tool names relative so a re-sorting patcher cannot drop them  (b337a8d)
- 2026-12-20  fix(magisk): name the pre-init partition the patch writes into its config  (8de8712)
- 2026-12-20  fix(magisk): unpack init-ld from its own library and patch in boot mode for the pre-init partition  (ee6343d)
- 2026-12-20  feat(magisk): bundle Magisk Alpha 31.1 and unpack its daemon and init loader  (3518763)
- 2026-12-20  fix(magisk): patch the boot in normal mode, not Samsung recovery mode  (042a6d8)
- 2026-12-20  fix(modules): label the remove/disable flags as adb data so the daemon reads them  (2b6aed4)
- 2026-12-20  fix(install): keep Magisk when an image with it is flashed, and drop the browser entry  (5807565)
- 2026-12-20  feat(ime): order candidates by real usage and read two syllables as a word  (aacccec)
- 2026-12-20  fix(ime): keep candidates when typing past a syllable and take the first on space  (61f4b90)
- 2026-12-20  feat(ime): type Chinese with a pinyin keyboard and a candidate bar  (4d4eee7)
- 2026-12-20  fix(home): read the owner's nickname from the Xiaomi account's own record  (e22e56f)
- 2026-12-20  chore: lock rusqlite for the account nickname  (15e50ff)
- 2026-12-20  feat(home): put the browser on the home page  (1b71c99)
- 2026-12-20  feat(browser): a page of the web with an address bar, back/forward/refresh and links  (e9a26da)
- 2026-12-20  fix(home): centre the owner's name on the device card's avatar  (7278d2f)
- 2026-12-20  feat(home): show the phone model as the title, the owner's nickname on the card, and keep Skyward when a boot image is flashed  (0758668)
- 2026-12-20  feat(net): read a web page's words and links for the browser  (488cf35)
- 2026-12-20  feat(install): auto-patch a root framework back into boot after a system install  (8604def)
- 2026-12-20  fix(modules): prefer the flat module copy over nested kernel-specific ones  (17b2146)
- 2026-12-20  chore: lock zune-jpeg for the avatar decoder  (800e05d)
- 2026-12-20  feat(ui): decode the Xiaomi account's JPEG avatar too  (774f361)
- 2026-12-19  fix(haydn): ship the touch driver without the boot-time firmware upgrade, loaded first  (e72f15d)
- 2026-12-19  feat(ui): show the owner's avatar on the device card  (a766171)
- 2026-12-19  fix(haydn): keep the touch controller awake so the first tap lands at once  (c79f93c)
- 2026-12-18  fix(ui): offer module install from the modules page with none served, and from the file page  (e3ed63a)
- 2026-12-18  style(ui): default to the light theme again  (94e64a0)
- 2026-12-18  perf(ui): skip the launch screen on touch for prompt unlocking  (7edea43)
- 2026-12-18  style(ui): dark pages in the reference palette, on by default  (f8d87cc)
- 2026-12-18  fix(apps): read APK zips directly for huge archives like QQ  (59ff7a7)
- 2026-12-18  fix(apps): read APK labels with a bounded raw zip reader  (1572f94)
- 2026-12-18  feat(apps): read ABX packages.xml for system app code paths  (85567ef)
- 2026-12-18  chore(apps): satisfy clippy in the label parser  (54d6720)
- 2026-12-18  chore(apps): satisfy clippy in the label parser  (b5fbcaf)
- 2026-12-18  feat(apps): show APK application names in the apps page  (8e0a98a)
- 2026-12-18  feat(apps): show each app's own name in the apps page  (3d9f979)
- 2026-12-18  fix(boot): read and switch HIDL 1.1 boot slots via GPT metadata  (2046e21)
- 2026-12-18  test: bring in the updated UI tests for the reference design  (b5cca74)
- 2026-12-18  test(ui): match the reference home, launch screen and apps design  (9fef587)
- 2026-12-18  perf(apps): walk every app's sizes across the phone's cores  (17b278f)
- 2026-12-18  chore(preview): render the pattern and password unlock screens  (a1ddb3c)
- 2026-12-18  merge: bring in 应用管理 (app manager) on haydn  (1e35e2e)
- 2026-12-18  feat(apps): manage installed apps on haydn from the data partition  (88b612e)
- 2026-12-18  chore(preview): render the home page through the launch and unlock flow  (b377c2c)
- 2026-12-18  feat(haydn): match the reference home, launch screen, and hybrid images page  (8466793)

