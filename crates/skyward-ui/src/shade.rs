//! The control centre pulled down from the top of the screen: the switches
//! for the WLAN and file transfer, the dark theme, and the sliders for the
//! panel's brightness and the motor's strength.

use crate::app::{Action, Slider, State, Switch};
use crate::canvas::Canvas;
use crate::color::Rgba;
use crate::font::Fonts;
use crate::geom::Rect;
use crate::icons::{self, Icon};
use crate::texts;
use crate::theme::Theme;
use crate::widgets;

/// The sheet's height, in dp: its title, the row of switches and the two
/// sliders, with the room under them.
const HEIGHT_DP: f32 = 340.0;
/// The room at the sheet's sides, and above its title.
const SIDE_DP: f32 = 16.0;
const TOP_DP: f32 = 56.0;
/// The title, and the room under it.
const TITLE_PX: f32 = 20.0;
const TITLE_GAP: f32 = 14.0;
// The switches, in dp: the row's height and the room between them, the
// corner of each one, the disc its icon sits on, and where its name is.
const TILE_H: f32 = 96.0;
const TILE_GAP: f32 = 8.0;
const TILE_RADIUS: f32 = 20.0;
const TILE_DISC: f32 = 44.0;
const TILE_DISC_CY: f32 = 34.0;
const TILE_LABEL_PX: f32 = 13.0;
const TILE_LABEL_BOTTOM: f32 = 18.0;
/// The room between the switches and the sliders, and between the sliders.
const SLIDERS_GAP: f32 = 18.0;
const SLIDER_GAP: f32 = 14.0;
const SLIDER_LABEL_PX: f32 = 13.2;
const SLIDER_LABEL_GAP: f32 = 6.0;
/// The room around a slider's track for a finger.
const SLIDER_TOUCH: f32 = 8.0;

/// The sheet's height in pixels.
pub fn height(t: &Theme) -> f32 {
    t.m.dp(HEIGHT_DP)
}

/// A switch on the control centre: what it turns, and how it stands.
pub(crate) struct Tile {
    /// What the switch says: the WLAN it is joined to, where it is, else
    /// what it turns.
    pub(crate) label: String,
    icon: Option<Icon>,
    /// The dark theme's crescent, which no icon of the pages draws.
    moon: bool,
    on: bool,
    action: Action,
}

/// Where the control centre's controls lie, and what they do, with the top
/// of the sheet at `top` on the screen.
pub struct Layout {
    /// Where the title's ink starts.
    pub title: Rect,
    pub tiles: Vec<(Rect, Action)>,
    /// Each slider: what it sets, its name, its track and the room around
    /// it a finger may land in.
    pub sliders: Vec<(Slider, Rect, Rect, Rect)>,
}

/// A control centre as one frame shows it, with what its controls do.
pub struct Panel {
    pub canvas: Canvas,
    pub tiles: Vec<(Rect, Action)>,
    pub sliders: Vec<(Slider, Rect)>,
}

/// The switches the phone offers, in the order the sheet shows them: its
/// WLAN where the recovery brings one up, file transfer, and the theme.
pub(crate) fn tiles(s: &State) -> Vec<Tile> {
    let lang = s.lang;
    let mut tiles = Vec::new();
    if let Some(w) = &s.wlan {
        // The network it is joined to stands on its switch in place of the
        // word for the radio.
        let joined = w.joined.as_ref().filter(|j| matches!(j.stage, skyward_net::wlan::Stage::Connected(_)));
        tiles.push(Tile {
            label: joined.map_or_else(|| lang.pick(texts::page::WLAN).to_string(), |j| j.name.clone()),
            icon: Some(Icon::Wlan),
            moon: false,
            on: !matches!(w.power, skyward_net::wlan::Power::Off | skyward_net::wlan::Power::Failed(_)),
            action: Action::Toggle(Switch::Wlan),
        });
    }
    tiles.push(Tile {
        label: lang.pick(texts::settings::FILE_TRANSFER).to_string(),
        icon: Some(Icon::Usb),
        moon: false,
        on: s.file_transfer,
        action: Action::Toggle(Switch::FileTransfer),
    });
    tiles.push(Tile {
        label: lang.pick(texts::shade::TORCH).to_string(),
        icon: Some(Icon::Torch),
        moon: false,
        on: s.torch,
        action: Action::Toggle(Switch::Torch),
    });
    tiles.push(Tile {
        label: lang.pick(texts::settings::DARK_MODE).to_string(),
        icon: None,
        moon: true,
        on: s.dark,
        action: Action::Theme { dark: !s.dark },
    });
    tiles
}

/// Where the controls lie with the sheet's top at `top`, in screen
/// coordinates.
pub fn layout(t: &Theme, s: &State, top: f32) -> Layout {
    let m = &t.m;
    let x = m.dp(SIDE_DP);
    let w = m.w as f32 - x * 2.0;
    let title = Rect::new(x + m.dp(2.0), top + m.dp(TOP_DP), w, m.dp(TITLE_PX));
    let mut y = title.y + title.h + m.dp(TITLE_GAP);
    let shown = tiles(s);
    let gap = m.dp(TILE_GAP);
    let tile_w = (w - gap * (shown.len() as f32 - 1.0)) / shown.len() as f32;
    let tiles: Vec<(Rect, Action)> = shown
        .iter()
        .enumerate()
        .map(|(i, tile)| (Rect::new(x + (tile_w + gap) * i as f32, y, tile_w, m.dp(TILE_H)), tile.action))
        .collect();
    y += m.dp(TILE_H) + m.dp(SLIDERS_GAP);
    let mut sliders = Vec::new();
    for which in [Slider::Brightness, Slider::Vibration] {
        let label = Rect::new(x, y, w, m.dp(SLIDER_LABEL_PX));
        let track = Rect::new(x, label.y + label.h + m.dp(SLIDER_LABEL_GAP), w, m.slider_h);
        let touch = Rect::new(x, track.y - m.dp(SLIDER_TOUCH), w, track.h + m.dp(SLIDER_TOUCH) * 2.0);
        sliders.push((which, label, track, touch));
        y = track.y + track.h + m.dp(SLIDER_GAP);
    }
    Layout { title, tiles, sliders }
}

/// The control centre with the sheet's top at `top` on the screen, drawn.
pub fn panel(t: &Theme, f: &Fonts, s: &State, top: f32) -> Panel {
    let m = &t.m;
    let h = height(t);
    let mut c = Canvas::new(m.w, h.ceil() as u32);
    // The sheet, its top corners above the screen so only its foot is
    // round.
    let radius = m.dp(28.0);
    c.fill_round_rect(0.0, -radius, m.w as f32, h + radius, radius, t.pal.card);
    let lay = layout(t, s, top);
    c.text_top(&f.heading, s.lang.pick(texts::shade::TITLE), lay.title.x, lay.title.y - top, m.dp(TITLE_PX), t.pal.text, Some(lay.title.w));
    for ((r, _), tile) in lay.tiles.iter().zip(tiles(s)) {
        let (fill, disc, ink) = if tile.on {
            (t.pal.accent.with_alpha(46), t.pal.accent, Rgba::rgb(255, 255, 255))
        } else {
            (t.pal.track, t.pal.card, t.pal.subtitle)
        };
        c.fill_round_rect(r.x, r.y - top, r.w, r.h, m.dp(TILE_RADIUS), fill);
        let (cx, cy, d) = (r.x + r.w / 2.0, r.y - top + m.dp(TILE_DISC_CY), m.dp(TILE_DISC));
        c.fill_circle(cx, cy, d / 2.0, disc);
        match tile.icon {
            Some(icon) => icons::glyph(&mut c, icon, cx, cy, d * 0.62, ink),
            None if tile.moon => {
                // A crescent: a disc with a bite of the one under it taken
                // out of it.
                c.fill_circle(cx, cy, d * 0.27, ink);
                c.fill_circle(cx + d * 0.12, cy - d * 0.12, d * 0.24, disc);
            }
            None => {}
        }
        let label_cy = r.y - top + r.h - m.dp(TILE_LABEL_BOTTOM);
        c.text_center_in(&f.body, &tile.label, cx, label_cy, m.dp(TILE_LABEL_PX), t.pal.text, r.w - m.dp(8.0));
    }
    for (which, label, track, _) in &lay.sliders {
        c.text_top(&f.body, s.lang.pick(which.name()), label.x + m.dp(2.0), label.y - top, m.dp(SLIDER_LABEL_PX), t.pal.subtitle, Some(label.w));
        widgets::slider(&mut c, t, track.x, track.y - top, track.w, which.level(s));
    }
    Panel { canvas: c, tiles: lay.tiles, sliders: lay.sliders.into_iter().map(|(which, _, _, touch)| (which, touch)).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skyward_net::wlan::Wlan;

    fn theme() -> Theme {
        Theme::light(1440, 3200, 3.5)
    }

    #[test]
    fn the_control_centres_controls_lie_inside_its_sheet() {
        let (t, f) = (theme(), crate::font::bundled());
        let s = State { wlan: Some(Wlan::default()), ..State::default() };
        let top = -100.0;
        let bottom = top + height(&t);
        let lay = layout(&t, &s, top);
        assert_eq!((lay.tiles.len(), lay.sliders.len()), (4, 2), "WLAN, file transfer, the torch, the dark theme, and two sliders");
        assert!(lay.title.y >= top && lay.title.y + lay.title.h < bottom);
        for (r, _) in &lay.tiles {
            assert!(r.x >= 0.0 && r.x + r.w <= t.m.w as f32 && r.y >= top && r.y + r.h < bottom, "{r:?}");
        }
        for (_, label, track, touch) in &lay.sliders {
            assert!(label.y > lay.tiles[0].0.y && track.y > label.y && track.y + track.h < bottom, "{track:?}");
            assert!(touch.y < track.y && touch.y + touch.h > track.y + track.h, "the room for a finger around the track");
        }
        let p = panel(&t, &f, &s, top);
        assert_eq!(p.canvas.h, height(&t).ceil() as u32);
        assert_eq!((p.tiles.len(), p.sliders.len()), (4, 2));
        // A phone without a WLAN of its own shows the two switches it has.
        assert_eq!(layout(&t, &State { wlan: None, ..s }, 0.0).tiles.len(), 3);
    }
}
