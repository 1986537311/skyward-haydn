//! The app list's rows: plain rows on the page, as a stock app manager draws
//! them, drawn only as they scroll into view so a phone with hundreds of
//! packages keeps just the rows on screen.

use crate::app::{Action, Rows};
use crate::canvas::Canvas;
use crate::color::Rgba;
use crate::files;
use crate::fmt;
use crate::font::Fonts;
use crate::icons::{self, Icon};
use crate::lang::Lang;
use crate::texts;
use crate::theme::Theme;
use skyward_apps::App;

/// The colours of the app tiles: user apps in the purple the home page's app
/// grid is, system apps in slate.
const PURPLE: Rgba = Rgba::rgb(0x77, 0x67, 0xf9);
const SLATE: Rgba = Rgba::rgb(0x8c, 0x9d, 0xb0);

const ROW_DP: f32 = 72.0;
/// What a second line of a package name adds to a row.
const NAME_LINE_DP: f32 = 22.33;
const ICON_DP: f32 = 40.0;
/// The gap between an app's tile and its text.
const ICON_GAP_DP: f32 = 16.0;
/// Room the text leaves at the right for the size and the chevron.
const TEXT_RIGHT_DP: f32 = 96.0;
/// How far in from the right edge the size ends, left of the chevron.
const SIZE_RIGHT_DP: f32 = 20.0;
const NAME_DP: f32 = 16.9;
/// The top of a package's first line in its row.
const NAME_TOP_DP: f32 = 19.0;
/// The baseline of the line under a package's name.
const LINE_BASE_DP: f32 = 53.33;

fn side(t: &Theme) -> f32 {
    t.m.margin + t.m.inner
}

fn text_x(t: &Theme) -> f32 {
    side(t) + t.m.dp(ICON_DP + ICON_GAP_DP)
}

fn text_right(t: &Theme) -> f32 {
    t.m.w as f32 - side(t) - t.m.dp(TEXT_RIGHT_DP)
}

fn name_width(t: &Theme) -> f32 {
    (text_right(t) - text_x(t)).max(0.0)
}

/// The list's rows for `apps`, the first starting at `top`, each touched to
/// open the app's own page; a row grows by a line for a display name on two.
pub fn rows(t: &Theme, f: &Fonts, apps: &[App], top: f32) -> Rows {
    let m = &t.m;
    let w = name_width(t);
    let mut y = top.round();
    let mut edges = Vec::with_capacity(apps.len() + 1);
    edges.push(y);
    for app in apps {
        let lines = files::name_lines(&f.heading, m.dp(NAME_DP), app.display_name(), w).len();
        y += (m.dp(ROW_DP) + m.dp(NAME_LINE_DP) * (lines - 1) as f32).round();
        edges.push(y);
    }
    Rows { edges, action: Some(Action::OpenApp) }
}

/// App `app`'s row over the whole of `c`, sized for it: its tile, its display
/// name on up to two lines (its own label, or its package name where the APK
/// named none), the line under it saying whether it is a user or a system app
/// and its uid, the room it takes at the right and a chevron for the page it
/// opens.
pub fn row(c: &mut Canvas, t: &Theme, f: &Fonts, l: Lang, app: &App) {
    let m = &t.m;
    c.clear(t.pal.bg);
    let cy = c.h as f32 / 2.0;
    let size = m.dp(ICON_DP);
    let (ix, iy) = (side(t), cy - size / 2.0);
    let color = if app.system { SLATE } else { PURPLE };
    icons::tile(c, t, ix, iy, color, Icon::Apps);
    let (x, w) = (text_x(t), name_width(t));
    let lines = files::name_lines(&f.heading, m.dp(NAME_DP), app.display_name(), w);
    for (k, line) in lines.iter().enumerate() {
        c.text_top(&f.heading, line, x, m.dp(NAME_TOP_DP + NAME_LINE_DP * k as f32), m.dp(NAME_DP), t.pal.text, None);
    }
    let base = m.dp(LINE_BASE_DP + NAME_LINE_DP * (lines.len() - 1) as f32);
    let kind = l.pick(if app.system { texts::apps::KIND_SYSTEM } else { texts::apps::KIND_USER });
    let sub = texts::apps::sub(l, kind, app.uid);
    c.text(&f.value, &sub, x, base, m.sub_px, t.pal.subtitle, Some(w));
    // The room the app takes ends left of the chevron, in line with the line
    // under the name.
    let total = fmt::bytes(app.total_size());
    let sx = m.w as f32 - side(t) - m.dp(SIZE_RIGHT_DP) - c.text_width(&f.value, &total, m.sub_px);
    c.text(&f.value, &total, sx, base, m.sub_px, t.pal.value, None);
    chevron(c, t, cy, t.pal.chevron);
}

/// The chevron a row ends in, as the file manager's rows draw theirs.
fn chevron(c: &mut Canvas, t: &Theme, cy: f32, color: Rgba) {
    let m = &t.m;
    let (x0, y0) = (m.w as f32 - side(t) - m.dp(10.0), cy - m.dp(8.0));
    let at = |v: f32, w: f32| (x0 + m.dp(v), y0 + m.dp(w));
    let (a, b, d) = (at(2.23, 1.94), at(8.28, 8.0), at(2.23, 14.06));
    let sw = m.dp(1.43);
    c.line(a.0, a.1, b.0, b.1, sw, color);
    c.line(b.0, b.1, d.0, d.1, sw, color);
}
