//! The window: the map and its ruler on the left, the list and what happens next on the right.

mod foot;
mod list;
mod map;
mod settings;

#[cfg(test)]
pub use list::thousands;

use rune::{Cx, El, col, el, row};

use crate::model::Ui;
use crate::theme::Look;

const PANEL_W: f32 = 408.0;
const PAD: f32 = 16.0;
const TOP: f32 = 52.0;
const RULER_H: f32 = 122.0;

pub fn view(s: &Ui, cx: &mut Cx<Ui>) -> El {
    let look = Look::new(cx.env().system_dark);
    cx.foreground(look.ink);
    let (w, h) = cx.window_size();
    let map_w = (w - PANEL_W - 2.0 * PAD).max(100.0);
    let map_h = (h - TOP - RULER_H).max(100.0);
    row()
        .w_full()
        .h_full()
        .fill(look.bg)
        .child(
            col()
                .w(w - PANEL_W)
                .h_full()
                .px(PAD)
                .child(
                    row()
                        .h(TOP)
                        .w_full()
                        .pl(80.0)
                        .items_center()
                        .window_drag()
                        .child(map::legend(s, &look, map_w)),
                )
                .child(map::map(s, &look, map_w, map_h))
                .child(map::ruler(s, &look, map_w).h(RULER_H)),
        )
        .child(
            col()
                .w(PANEL_W)
                .h_full()
                .fill(look.panel)
                .children(if s.settings.is_some() {
                    vec![settings::settings(s, &look)]
                } else {
                    vec![
                        list::header(s, &look),
                        el().w_full().h(1.0).fill(look.line()),
                        list::list(s, &look),
                        foot::foot(s, &look),
                    ]
                }),
        )
}
