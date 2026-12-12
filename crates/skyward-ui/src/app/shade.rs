//! The control centre pulled down from the top of the screen: how far it
//! has come, and what a finger on it does.

use super::*;

/// The spring the control centre opens and shuts on.
const SHADE_PERIOD: f32 = 0.36;
/// How far down the control centre has to come to open when it was shut.
const OPEN_AT: f32 = 0.40;
/// How far up it has to go to shut once it was open: less than
/// [`OPEN_AT`], so a sheet pulled up a little springs back open rather than
/// shut.
const CLOSE_AT: f32 = 0.60;
/// A finger moving this fast, in dp a second, opens the control centre
/// wherever it has come to, and one moving up this fast shuts it: a quick
/// flick answers at once, however short.
const FLING_DP: f32 = 250.0;

/// The control centre: how far down it has come, from 0 shut to 1 open,
/// and the spring bringing it to rest.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shade {
    pub level: f32,
    /// Where the spring is going, and the spring itself, in thousandths of
    /// the way there.
    spring: Option<(Spring, f32)>,
}

impl Shade {
    /// Whether the control centre shows, or is on its way.
    pub fn shown(&self) -> bool {
        self.level > 0.0 || self.spring.is_some()
    }

    /// Whether the control centre is on its way open or shut.
    pub fn moving(&self) -> bool {
        self.spring.is_some()
    }
}

impl App {
    /// Whether the control centre shows, or is on its way.
    pub fn shade_shown(&self) -> bool {
        self.shade.shown()
    }

    /// The top of the control centre's sheet on the screen.
    pub fn shade_top(&self, t: &Theme) -> f32 {
        -crate::shade::height(t) * (1.0 - self.shade.level)
    }

    /// A finger came down over whatever page shows: the control centre takes
    /// it while it is up, and the top of the screen pulls it down when it is
    /// not. Whether it took the touch.
    pub(super) fn shade_down(&mut self, t: &Theme, x: f32, y: f32, now: u64) -> bool {
        if self.shade.shown() {
            let top = self.shade_top(t);
            let lay = crate::shade::layout(t, &self.state, top);
            if let Some(&(_, action)) = lay.tiles.iter().find(|(r, _)| r.contains(x, y)) {
                self.drag = Drag::Press { x, y, action: Some(action), edge: None, at: now };
            } else if let Some(&(which, _, track, _)) = lay.sliders.iter().find(|(_, _, _, r)| r.contains(x, y)) {
                self.set_shade_level(which, (x - track.x) / track.w);
                self.drag = Drag::ShadeSlider(which, track);
            } else {
                // The sheet itself, or the page under and around it: a drag
                // moves it, and letting it go closes it when the finger
                // landed on the page.
                let scrim = y > top + crate::shade::height(t);
                self.drag = Drag::Shade { start: y, level: self.shade.level, scrim, last: y, down: false, moved: false };
            }
            self.dirty = true;
            return true;
        }
        // The status bar pulls it down.
        if y <= t.m.dp(SHADE_PULL_DP) {
            self.drag = Drag::Shade { start: y, level: 0.0, scrim: false, last: y, down: false, moved: false };
            self.dirty = true;
            return true;
        }
        false
    }

    /// A finger at `y` pulls the control centre down from where it came
    /// down at `start`, when it stood at `level`.
    pub(super) fn shade_pull(&mut self, t: &Theme, y: f32, start: f32, level: f32) {
        let next = (level + (y - start) / crate::shade::height(t)).clamp(0.0, 1.0);
        if next != self.shade.level {
            self.shade.level = next;
            self.shade.spring = None;
            self.dirty = true;
        }
    }

    /// The finger let go of the control centre: it stays where it has come
    /// far enough, and shuts otherwise. A finger lifted moving down fast
    /// opens it wherever it is, one lifted moving up fast shuts it, one
    /// pulled back down after pushing it up keeps it open, and one that
    /// only landed on the page under it, without moving, shuts it.
    pub(super) fn shade_let_go(&mut self, t: &Theme, now: u64, scrim: bool, down: bool, moved: bool, level0: f32) {
        let speed = self.tracker.velocity(now);
        let fling = t.m.dp(FLING_DP);
        let level = self.shade.level;
        // A sheet already open stays open unless pulled well up, where one
        // shut needs a longer pull down to open.
        let keep = if level0 > OPEN_AT { CLOSE_AT } else { OPEN_AT };
        let open = if scrim && !moved {
            false
        } else if (down && level > keep) || (moved && level0 > OPEN_AT && level + 0.02 >= level0) || speed >= fling {
            true
        } else if speed <= -fling {
            false
        } else {
            level > keep
        };
        self.settle_shade_moving(now, open, speed / crate::shade::height(t) * 1000.0);
    }

    /// The control centre springs open, or shut.
    pub fn settle_shade(&mut self, now: u64, open: bool) {
        self.settle_shade_moving(now, open, 0.0);
    }

    /// [`App::settle_shade`], carrying the speed the finger had, in
    /// thousandths of the way a second.
    fn settle_shade_moving(&mut self, now: u64, open: bool, speed: f32) {
        let target = if open { 1.0 } else { 0.0 };
        if self.shade.level == target {
            self.shade.spring = None;
            return;
        }
        self.shade.spring = Some((Spring::new(now, (self.shade.level - target) * 1000.0, speed, SHADE_PERIOD), target));
        self.dirty = true;
    }

    /// The control centre goes at once, as a page opens over it or the
    /// panel goes off.
    pub(super) fn drop_shade(&mut self) {
        if self.shade.shown() {
            self.shade = Shade::default();
            self.dirty = true;
        }
    }

    /// Time passes: the control centre moves on its spring.
    pub(super) fn tick_shade(&mut self, now: u64) {
        let Some((spring, target)) = self.shade.spring else { return };
        let (x, done) = spring.at(now);
        let level = if done { target } else { (target + x / 1000.0).clamp(0.0, 1.0) };
        if level != self.shade.level {
            self.shade.level = level;
            self.dirty = true;
        }
        if done {
            self.shade.spring = None;
        }
    }

    /// Set one of the control centre's sliders to `level` of its span, as a
    /// finger drags it.
    pub(super) fn set_shade_level(&mut self, which: Slider, level: f32) {
        let floor = if which == Slider::Brightness { MIN_BRIGHTNESS } else { 0.0 };
        let value = level.clamp(floor, 1.0);
        match which {
            Slider::Brightness => self.state.brightness = value,
            Slider::Vibration => self.state.vibration = value,
        }
        self.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::*;

    fn opened_shade(f: &Fonts, i: &DeviceInfo) -> App {
        let mut app = opened(Screen::Settings, f, i);
        app.state.wlan = Some(Wlan::default());
        app.frame(f, i);
        // Pulled down from the status bar and let go.
        let t = app.theme();
        app.touch(Touch::Down(0, W as f32 / 2.0, 5.0), f, 0);
        app.touch(Touch::Move(0, W as f32 / 2.0, crate::shade::height(&t)), f, 100);
        app.touch(Touch::Up(0), f, 200);
        app.tick(2000);
        assert_eq!(app.shade.level, 1.0, "it stays open");
        app
    }

    fn spot_of(app: &mut App, f: &Fonts, i: &DeviceInfo, action: Action) -> (f32, f32) {
        let t = app.theme();
        app.frame(f, i);
        let lay = crate::shade::layout(&t, &app.state, app.shade_top(&t));
        lay.tiles.iter().find(|(_, a)| *a == action).expect("a switch on the control centre").0.centre()
    }

    /// Tap the control centre's switch that does `action`.
    fn tap_shade(app: &mut App, f: &Fonts, i: &DeviceInfo, action: Action, now: u64) -> Vec<Effect> {
        let (x, y) = spot_of(app, f, i, action);
        let mut fx = app.touch(Touch::Down(0, x, y), f, now);
        fx.extend(app.touch(Touch::Up(0), f, now));
        fx
    }

    #[test]
    fn a_pull_from_the_top_opens_the_control_centre_and_a_tap_on_the_page_closes_it() {
        let f = fonts();
        let mut app = App::new(Screen::Home, W, H, PPD);
        let t = app.theme();
        assert!(!app.shade_shown());
        app.touch(Touch::Down(0, W as f32 / 2.0, 5.0), &f, 0);
        app.touch(Touch::Move(0, W as f32 / 2.0, 100.0), &f, 50);
        assert!(app.shade.level > 0.05 && app.shade.level < 0.5, "it follows the finger: {}", app.shade.level);
        app.touch(Touch::Up(0), &f, 100);
        app.tick(3000);
        assert_eq!(app.shade.level, 0.0, "short of half, it shuts again");
        // A pull past half stays, and a tap under the sheet shuts it.
        app.touch(Touch::Down(0, W as f32 / 2.0, 5.0), &f, 4000);
        app.touch(Touch::Move(0, W as f32 / 2.0, crate::shade::height(&t)), &f, 4350);
        app.touch(Touch::Up(0), &f, 4400);
        app.tick(6000);
        assert_eq!(app.shade.level, 1.0);
        let low = (W as f32 / 2.0, t.m.h as f32 * 0.85);
        app.touch(Touch::Down(0, low.0, low.1), &f, 7000);
        app.touch(Touch::Up(0), &f, 7050);
        app.tick(8000);
        assert_eq!(app.shade.level, 0.0, "a tap on the page under it shuts it");
        // Opened again, the back key shuts it and leaves the page.
        app.touch(Touch::Down(0, W as f32 / 2.0, 5.0), &f, 9000);
        app.touch(Touch::Move(0, W as f32 / 2.0, crate::shade::height(&t)), &f, 9350);
        app.touch(Touch::Up(0), &f, 9400);
        app.tick(11_000);
        assert_eq!(app.shade.level, 1.0);
        assert_eq!(app.key(Key::Back, 12_000), vec![], "the page is left where it is");
        app.tick(13_000);
        assert_eq!((app.shade.level, app.screen()), (0.0, Screen::Home), "back shuts the control centre");
    }

    #[test]
    fn the_switches_turn_the_wlan_file_transfer_and_the_theme() {
        let (f, i) = (fonts(), info());
        let mut app = opened_shade(&f, &i);
        assert_eq!(tap_shade(&mut app, &f, &i, Action::Toggle(Switch::Wlan), 3000), vec![Effect::Wlan(true)]);
        assert!(matches!(app.state.wlan.as_ref().expect("a WLAN").power, Power::Starting), "it comes up");
        assert_eq!(tap_shade(&mut app, &f, &i, Action::Toggle(Switch::FileTransfer), 3100), vec![Effect::FileTransfer(false)]);
        assert!(!app.state.file_transfer);
        tap_shade(&mut app, &f, &i, Action::Theme { dark: true }, 3200);
        assert!(app.state.dark && app.theme().dark, "the dark theme");
        assert_eq!(app.shade.level, 1.0, "the control centre stays");
    }

    #[test]
    fn a_slider_of_the_control_centre_sets_the_brightness_and_the_motor() {
        let (f, i) = (fonts(), info());
        let mut app = opened_shade(&f, &i);
        let t = app.theme();
        let lay = crate::shade::layout(&t, &app.state, app.shade_top(&t));
        let (_, _, track, _) = *lay.sliders.iter().find(|(which, ..)| *which == Slider::Brightness).expect("a brightness slider");
        let (x, y) = (track.x + track.w * 0.75, track.y + track.h / 2.0);
        app.touch(Touch::Down(0, x, y), &f, 4000);
        app.touch(Touch::Move(0, x, y), &f, 4050);
        assert!((app.state.brightness - 0.75).abs() < 0.01, "the brightness follows: {}", app.state.brightness);
        assert!(app.touch(Touch::Up(0), &f, 4100).is_empty());
        let (_, _, track, _) = *lay.sliders.iter().find(|(which, ..)| *which == Slider::Vibration).expect("a vibration slider");
        let (x, y) = (track.x + track.w * 0.4, track.y + track.h / 2.0);
        app.touch(Touch::Down(0, x, y), &f, 5000);
        app.touch(Touch::Move(0, x, y), &f, 5050);
        assert!((app.state.vibration - 0.4).abs() < 0.01);
        assert_eq!(app.touch(Touch::Up(0), &f, 5100), vec![Effect::Haptic], "the motor at the strength set");
    }

    #[test]
    fn a_quick_pull_opens_the_control_centre_however_short_and_a_quick_push_shuts_it() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Home, W, H, PPD);
        // Sixteen pixels in eight milliseconds: fast enough to open it.
        app.touch(Touch::Down(0, W as f32 / 2.0, 5.0), &f, 0);
        app.touch(Touch::Move(0, W as f32 / 2.0, 21.0), &f, 8);
        app.touch(Touch::Up(0), &f, 12);
        app.tick(2000);
        assert_eq!(app.shade.level, 1.0, "a quick flick opens it, short as it was");
        // Open, a quick push back up shuts it, far down as it was.
        app.touch(Touch::Down(0, W as f32 / 2.0, 290.0), &f, 4000);
        app.touch(Touch::Move(0, W as f32 / 2.0, 270.0), &f, 4008);
        app.touch(Touch::Up(0), &f, 4012);
        app.tick(6000);
        assert_eq!(app.shade.level, 0.0, "a quick push shuts it");
        // Pulled up and back down before letting go, it stays open.
        let mut app = opened_shade(&f, &i);
        app.touch(Touch::Down(0, W as f32 / 2.0, 290.0), &f, 10_000);
        app.touch(Touch::Move(0, W as f32 / 2.0, 200.0), &f, 10_008);
        app.touch(Touch::Move(0, W as f32 / 2.0, 210.0), &f, 10_012);
        app.touch(Touch::Up(0), &f, 10_016);
        app.tick(12_000);
        assert_eq!(app.shade.level, 1.0, "pulled back down, it stays open");
    }

    #[test]
    fn pushing_up_from_the_page_under_the_open_centre_and_back_down_keeps_it_open() {
        let (f, i) = (fonts(), info());
        let mut app = opened_shade(&f, &i);
        let (x, y) = (W as f32 / 2.0, H as f32 * 0.85);
        app.touch(Touch::Down(0, x, y), &f, 5000);
        app.touch(Touch::Move(0, x, y - 60.0), &f, 5050);
        app.touch(Touch::Move(0, x, y), &f, 5100);
        app.touch(Touch::Up(0), &f, 5150);
        app.tick(7000);
        assert_eq!(app.shade.level, 1.0, "back where it began, it stays open");
        // A tap there, without moving, still shuts it.
        app.touch(Touch::Down(0, x, y), &f, 8000);
        app.touch(Touch::Up(0), &f, 8050);
        app.tick(10_000);
        assert_eq!(app.shade.level, 0.0);
    }

    #[test]
    fn the_page_under_the_control_centre_dims_rather_than_going_black() {
        let (f, i) = (fonts(), info());
        let mut plain = opened(Screen::Settings, &f, &i);
        let mut shaded = opened_shade(&f, &i);
        let (mut a, mut b) = (Canvas::new(W, H), Canvas::new(W, H));
        plain.compose(&mut a, &f, &i, "12:00", 3000);
        shaded.compose(&mut b, &f, &i, "12:00", 3000);
        // Below the sheet, where the page still shows.
        let (x, y) = (W as f32 / 2.0, H as f32 * 0.9);
        let (before, after) = (grey_at(&a, x, y), grey_at(&b, x, y));
        assert!(after < before, "the page dims: {before} -> {after}");
        assert!(after > 0, "and keeps its light, rather than going black");
    }

    #[test]
    fn an_open_centre_pulled_up_a_little_springs_back_open() {
        let (f, i) = (fonts(), info());
        let mut app = opened_shade(&f, &i);
        // Taken from fully open up a little and let go slowly: it comes
        // back rather than shutting.
        app.touch(Touch::Down(0, W as f32 / 2.0, 680.0), &f, 5000);
        app.touch(Touch::Move(0, W as f32 / 2.0, 580.0), &f, 5300);
        app.touch(Touch::Up(0), &f, 5350);
        assert!(app.shade.level < 1.0, "pulled up from open: {}", app.shade.level);
        app.tick(8000);
        assert_eq!(app.shade.level, 1.0, "it springs back open");
    }

    #[test]
    fn a_joined_wlan_stands_on_its_switch_by_name() {
        let joined = State { wlan: Some(connected("Home Wi-Fi")), ..State::default() };
        assert_eq!(crate::shade::tiles(&joined)[0].label, "Home Wi-Fi");
        let off = State { wlan: Some(Wlan::default()), ..State::default() };
        assert_eq!(crate::shade::tiles(&off)[0].label, "WLAN", "the word for the radio while it is joined to nothing");
    }

    #[test]
    fn a_page_opened_under_the_control_centre_takes_it_away() {
        let (f, i) = (fonts(), info());
        let mut app = opened_shade(&f, &i);
        app.act(Action::Open(Screen::Reboot), 3000);
        assert!(!app.shade_shown(), "the page has it");
    }
}
