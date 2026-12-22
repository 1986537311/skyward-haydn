//! Renders pages of the recovery for the haydn panel, without the phone:
//! `cargo run -p skyward-ui --example preview -- /root/preview`.
//!
//! Each page is composed by the same `App` the recovery shows, on a
//! 1080x2400 panel at 440 dpi, with the bundled fonts and a Redmi K40 Pro's
//! details. It is a development aid for looking at the layout on the
//! computer.

use skyward_apps::App as InstalledApp;
use skyward_info::{Battery, Boot, Charge, DeviceInfo};
use skyward_ui::app::{App, Data, Keys, Screen};
use skyward_ui::{Canvas, Fonts, Lang};
use skyward_vab::{Slot, SnapshotState};
use std::fs::File;
use std::path::{Path, PathBuf};

const W: u32 = 1080;
const H: u32 = 2400;
const PPD: f32 = 2.75;

fn info() -> DeviceInfo {
    let battery = Battery {
        level: 86,
        charge: Charge::Discharging,
        temp: Some(312),
        health: Some("Good".into()),
        cycles: None,
        design: None,
        full: None,
        voltage: None,
        quick: false,
        plugged: false,
    };
    DeviceInfo {
        model: "Redmi K40 Pro".into(),
        codename: "haydn".into(),
        names: vec!["haydn".into()],
        soc: None,
        cpu: None,
        ram_kib: Some(7_700_000),
        panel: Some((W, H)),
        screen: Some(6.67),
        os_version: Some("OS1.0.15.0.UKKCNXM".into()),
        android: Some("14".into()),
        locale: Some("zh-CN".into()),
        time_zone: Some("Asia/Shanghai".into()),
        security_patch: None,
        kernel: Some("5.4.274-qgki-gcc3ec22f5061".into()),
        storage: Some(skyward_info::Storage { total: 128_000_000_000, free: Some(60_000_000_000) }),
        battery: Some(battery),
        cpu_temp: Some(381),
        wifi_temp: Some(356),
        slot: Some(Slot::B),
        snapshot: SnapshotState::None,
        boot: Boot { unlocked: Some(true), verified: Some("orange".into()) },
    }
}

fn sample_apps() -> Vec<InstalledApp> {
    let app = |package: &str, label: &str, uid: u32, system: bool, code: u64, data: u64, external: u64| InstalledApp {
        package: package.into(),
        label: Some(label.into()),
        uid,
        system,
        installer: if system { "@system".into() } else { "com.xiaomi.market".into() },
        data_dir: format!("/data/user/0/{package}"),
        code_dirs: vec![std::path::PathBuf::from(format!("/data/app/~~sample==/{package}-sample=="))],
        code_size: code,
        data_size: data,
        external_size: external,
    };
    vec![
        app("com.tencent.mm", "微信", 10298, false, 689_000_000, 3_421_000_000, 82_000_000),
        app("com.quark.browser", "夸克", 10299, false, 412_000_000, 286_000_000, 0),
        app("com.example.notes", "笔记", 10300, false, 18_000_000, 2_400_000, 0),
        app("com.miui.securitycenter", "手机管家", 1000, true, 96_000_000, 14_000_000, 0),
        app("com.android.settings", "设置", 1000, true, 42_000_000, 3_000_000, 0),
    ]
}

fn render(out: &Path, name: &str, screen: Screen, configure: impl FnOnce(&mut App), now: u64) -> anyhow::Result<()> {
    let fonts = fonts()?;
    let info = info();
    let mut app = App::new(screen, W, H, PPD);
    app.state.lang = Lang::Hans;
    configure(&mut app);
    let _ = app.arrive();
    let _ = app.tick(now);
    let mut canvas = Canvas::new(W, H);
    app.compose(&mut canvas, &fonts, &info, "18:20", now);
    let path = out.join(name);
    let mut file = File::create(&path)?;
    canvas.write_png(&mut file)?;
    println!("{}", path.display());
    Ok(())
}

fn fonts() -> anyhow::Result<Fonts> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    Fonts::load(
        root.join("resources/fonts/MiSansVF.ttf"),
        0,
        root.join("resources/fonts/KirkMono-Regular.ttf"),
    )
}

fn splash_check() {
    // What the launch screen asks for, and where it goes once the data
    // partition has answered: the unlock page while a lock waits, home once
    // the files are open.
    let mut open = App::new(Screen::Splash, W, H, PPD);
    let fx = open.arrive();
    println!("splash arrive: {} effects, data={:?}, screen={:?}", fx.len(), open.state.data, open.screen());
    open.data_waiting(None);
    let _ = open.tick(1000);
    let _ = open.tick(3300);
    println!("splash done open: data={:?}, screen={:?}", open.state.data, open.screen());

    let mut locked = App::new(Screen::Splash, W, H, PPD);
    let _ = locked.arrive();
    locked.data_waiting(Some((0, Keys::Digits)));
    let _ = locked.tick(1000);
    let _ = locked.tick(3300);
    println!("splash done locked: data={:?}, screen={:?}", locked.state.data, locked.screen());
}

/// The home page as the unlock flow leaves it: through the launch screen,
/// the unlock page and the data partition opening, rather than built at
/// home from the start.
fn home_after_unlock(out: &Path) -> anyhow::Result<()> {
    let fonts = fonts()?;
    let info = info();
    let mut app = App::new(Screen::Splash, W, H, PPD);
    app.state.lang = Lang::Hans;
    let _ = app.arrive();
    app.data_waiting(Some((0, Keys::Digits)));
    let _ = app.tick(1000);
    let _ = app.tick(3300);
    app.data_waiting(None);
    let _ = app.tick(4000);
    println!("after unlock: data={:?}, screen={:?}", app.state.data, app.screen());
    let mut canvas = Canvas::new(W, H);
    app.compose(&mut canvas, &fonts, &info, "18:20", 4000);
    let path = out.join("home-after-unlock.png");
    let mut file = File::create(&path)?;
    canvas.write_png(&mut file)?;
    println!("{}", path.display());
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let out = std::env::args().nth(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/root/preview"));
    if std::env::args().any(|a| a == "--check") {
        splash_check();
        return Ok(());
    }
    std::fs::create_dir_all(&out)?;
    render(&out, "splash.png", Screen::Splash, |_| {}, 1200)?;
    render(&out, "home.png", Screen::Home, |app| app.state.data = Data::Open, 5000)?;
    render(&out, "home-obsidian.png", Screen::Home, |app| {
        app.state.data = Data::Open;
        app.state.preset = skyward_ui::theme::Preset::Obsidian;
        app.state.dark = true;
        app.state.accent = Some(1);
    }, 5000)?;
    render(&out, "theme.png", Screen::Theme, |app| {
        app.state.preset = skyward_ui::theme::Preset::Obsidian;
        app.state.dark = true;
        app.state.accent = Some(1);
    }, 5000)?;
    render(&out, "pinyin-ni.png", Screen::Search, |app| { app.state.pinyin = true; app.state.pinyin_buf = "ni".into(); }, 5000)?;
    render(&out, "pinyin-browser.png", Screen::Browser, |app| { app.state.pinyin = true; app.state.pinyin_buf = "ni".into(); }, 5000)?;
    home_after_unlock(&out)?;
    render(
        &out,
        "decrypt-pin.png",
        Screen::Decrypt,
        |app| app.state.data = Data::Locked { user: 0, keys: Keys::Digits, checking: false },
        5000,
    )?;
    render(
        &out,
        "decrypt-pattern.png",
        Screen::Decrypt,
        |app| app.state.data = Data::Locked { user: 0, keys: Keys::Pattern, checking: false },
        5000,
    )?;
    render(
        &out,
        "decrypt-password.png",
        Screen::Decrypt,
        |app| app.state.data = Data::Locked { user: 0, keys: Keys::Letters, checking: false },
        5000,
    )?;
    render(&out, "hybrid.png", Screen::HybridImages, |app| app.state.data = Data::Open, 5000)?;
    render(&out, "modules.png", Screen::Modules, |app| {
        app.state.data = Data::Open;
        app.set_modules(Ok(skyward_root::Store { installed: None, modules: vec![] }));
    }, 5000)?;
    render(&out, "apps.png", Screen::Apps, |app| {
        app.state.data = Data::Open;
        app.state.apps = Some(Ok(sample_apps()));
    }, 5000)?;
    render(&out, "backup.png", Screen::Backup, |app| { app.state.data = Data::Open; }, 5000)?;
    render(&out, "app-info.png", Screen::AppInfo, |app| {
        app.state.data = Data::Open;
        app.state.apps = Some(Ok(sample_apps()));
        app.state.app = Some("com.tencent.mm".into());
    }, 5000)?;
    render(&out, "advanced.png", Screen::Advanced, |app| app.state.data = Data::Open, 5000)?;
    render(&out, "search.png", Screen::Search, |app| app.state.data = Data::Open, 5000)?;
    render(
        &out,
        "settings.png",
        Screen::Settings,
        |app| {
            app.state.data = Data::Open;
            app.state.wlan = Some(skyward_net::wlan::Wlan { power: skyward_net::wlan::Power::On, ..Default::default() });
        },
        5000,
    )?;
    Ok(())
}
