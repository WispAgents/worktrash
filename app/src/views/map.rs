//! The map: one tile per folder, as big as the space it takes. Above it the kinds, below it the
//! ruler that picks by age.

use rune::{
    Color, Cursor, Curve, Drag, Easing, El, Key, KeyEvent, Phase as Press, Spring, Transition, Tx,
    col, el, row, spacer, text,
};
use worktrash::rules::Kind;
use worktrash::sweep::Can;
use worktrash::{ago, size, tilde};

use crate::model::{At, Entry, Phase, STOPS, Tile, Ui};
use crate::theme::{Look, body, sign};
use crate::views::list::{switch, switch_box, switch_ink, thousands};

/// Tiles change places and come back on this.
const MOVE: Spring = Spring::new(0.55, 0.12);

/// The kinds: what each colour means, and a switch for all of it.
pub fn legend(s: &Ui, look: &Look, w: f32) -> El {
    let roomy = w > 700.0;
    let there = |k: &Kind| {
        s.all.iter().any(|e| {
            e.at == At::Disk && e.item.can() != Can::Stay && e.item.bytes > 0 && e.item.kind == *k
        })
    };
    let kinds: Vec<Kind> = Kind::ALL.into_iter().filter(there).collect();
    // Six kinds with their sizes need more room than the window has at its usual width.
    let sizes = roomy && (kinds.len() < 5 || w > 1080.0);
    let mut r = row().gap(if roomy { 20.0 } else { 14.0 }).items_center();
    for k in kinds {
        let kind = Some(k);
        let (_, bytes) = s.shown(k);
        let name = row()
            .key(format!("legend-{}", k.id()))
            .help(format!("Pick all {}", k.title().to_lowercase()));
        r = r.child(
            switch(name, s, kind)
                .gap(7.0)
                .items_center()
                .child(switch_box(s, look, kind))
                .child(
                    text(match k {
                        Kind::Trim => "Old parts",
                        Kind::Shared => "Shared",
                        k => k.title(),
                    })
                    .font(body(13.0, 600.0))
                    .color(switch_ink(s, look, kind)),
                )
                .child(if sizes && bytes > 0 {
                    text(size::human(bytes))
                        .font(body(13.0, 400.0))
                        .color(look.dim())
                } else {
                    el()
                }),
        );
    }
    r
}

pub fn map(s: &Ui, look: &Look, w: f32, h: f32) -> El {
    let tiles = s.tiles(w, h);
    let mut m = el().key("map").size(w, h).clip_rounded(10.0);
    if tiles.is_empty() {
        return m.child(empty(s, look));
    }
    for t in &tiles {
        m = m.child(tile(s, look, t, h));
    }
    m
}

fn empty(s: &Ui, look: &Look) -> El {
    let (title, under) = match s.phase {
        Phase::Scanning => (
            "Looking through your folders",
            format!("{} read so far", thousands(s.read)),
        ),
        _ if s.recent().0 > 0 => (
            "Nothing here is that old",
            "Drag the ruler to the left to see what's more recent.".into(),
        ),
        _ => (
            "Nothing left to throw away",
            "Everything here is in use, or yours to keep.".into(),
        ),
    };
    col()
        .key("empty")
        .w_full()
        .h_full()
        .radius(10.0)
        .fill(look.well())
        .center()
        .gap(6.0)
        .child(text(title).font(sign(26.0)).color(look.ink))
        .child(text(under).font(body(13.0, 400.0)).color(look.dim()))
}

fn tile(s: &Ui, look: &Look, t: &Tile, map_h: f32) -> El {
    let first = &s.all[t.of[0]];
    let alone = t.of.len() == 1;
    let (n, _) = s.picked_in(&t.of);
    let fallen = t.of.iter().all(|&n| s.all[n].at != At::Disk);
    let on = fallen || n == t.of.len(); // it keeps its colour on the way down
    let busy = t.of.iter().all(|&n| s.all[n].item.can() == Can::InUse);
    let bytes: u64 = t.of.iter().map(|&n| s.all[n].item.bytes).sum();
    let turn = match first.at {
        At::Falling(a) => a,
        _ => 0.0,
    };
    let ink = if on { look.on_kind(t.kind) } else { look.ink };
    let fill = if on {
        look.kind(t.kind)
    } else if n > 0 {
        look.rest(t.kind).mix(look.kind(t.kind), 0.45)
    } else if busy {
        look.well()
    } else {
        look.rest(t.kind)
    };
    let pointed = s.hover.is_some_and(|h| t.of.contains(&h));
    let key = if alone {
        first.key.clone()
    } else {
        format!("small-{}", t.kind.id())
    };
    let r = t.rect;
    let of = t.of.clone();
    let hovered = t.of[0];
    let mut e = col()
        .key(format!("tile-{key}"))
        .absolute(r.x, r.y)
        .size(r.w, r.h)
        .radius(r.w.min(r.h).min(24.0) * 0.25)
        .fill(fill)
        .motion(MOVE)
        // Gravity on the way out, a spring on the way back.
        .offset(0.0, if fallen { map_h - r.y + 60.0 } else { 0.0 })
        .rotate(turn)
        .transition(Transition::scale(0.92))
        .cursor(Cursor::Pointer)
        .role("checkbox")
        .checked(on)
        .label(label(s, first, t, bytes))
        .help(help(s, first, t, bytes))
        .on_hover_change(move |s: &mut Ui, over: bool, _: &mut Tx| {
            if over {
                s.hover = Some(hovered);
            } else if s.hover == Some(hovered) {
                s.hover = None;
            }
        })
        .on_press(move |s: &mut Ui| s.flip(&of));
    e = if fallen {
        let fall = Curve::tween(0.62, Easing::cubic(0.55, 0.0, 0.9, 0.55));
        e.offset_motion(fall).rotate_motion(fall)
    } else {
        e.offset_motion(MOVE).rotate_motion(MOVE)
    };
    if pointed {
        e = e.border(2.0, look.ink);
    }
    e.child(words(first, t, bytes, ink, on, busy))
}

/// What fits on the tile: its name, then its size, then what it is.
fn words(first: &Entry, t: &Tile, bytes: u64, ink: Color, on: bool, busy: bool) -> El {
    let r = t.rect;
    if r.w < 58.0 || r.h < 26.0 {
        return el();
    }
    let alone = t.of.len() == 1;
    let name = if alone {
        first.item.name.clone()
    } else {
        format!("{} smaller", t.of.len())
    };
    let big = r.w > 150.0 && r.h > 104.0;
    let pad = if big { 12.0 } else { 7.0 };
    let folder = first
        .item
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned());
    // `shop/web` says most at its end, a plain name at its start.
    let deep = name.contains('/');
    let title = text(name)
        .font(body(if big { 14.0 } else { 11.5 }, 600.0))
        .color(ink);
    let title = if deep {
        title.truncate_head()
    } else {
        title.truncate()
    };
    let mut c = col().w_full().h_full().padding(pad).gap(1.0).child(title);
    if big {
        let under = match (&folder, first.item.kind) {
            _ if !alone => String::new(),
            (_, Kind::Trim) => "old parts of its build".into(),
            // Its name says it already.
            (_, Kind::Shared) => first.item.why().into(),
            (Some(f), k) if k != Kind::Worktree && busy => format!("{f}, in use today"),
            (Some(f), k) if k != Kind::Worktree => f.clone(),
            _ => first.item.why().into(),
        };
        c = c.child(
            text(under)
                .font(body(12.0, 400.0))
                .color(ink.alpha(0.78))
                .truncate(),
        );
        let pt = (r.w.min(r.h * 1.3) * 0.17).clamp(22.0, 54.0);
        c = c.child(spacer()).child(
            row()
                .w_full()
                .items_center()
                .child(text(size::human(bytes)).font(sign(pt)).color(ink))
                .child(spacer())
                .child(if on {
                    text("✓").font(body(18.0, 700.0)).color(ink)
                } else {
                    el()
                }),
        );
    } else if r.h > 42.0 {
        c = c.child(
            text(size::human(bytes))
                .font(body(11.0, 400.0))
                .color(ink.alpha(0.8))
                .truncate(),
        );
    }
    c
}

fn label(s: &Ui, e: &Entry, t: &Tile, bytes: u64) -> String {
    if t.of.len() > 1 {
        return format!(
            "{} smaller {}, {}",
            t.of.len(),
            t.kind.title(),
            size::human(bytes)
        );
    }
    format!("{}, {}", tilde(&e.item.path, &s.home), size::human(bytes))
}

fn help(s: &Ui, e: &Entry, t: &Tile, bytes: u64) -> String {
    if t.of.len() > 1 {
        return label(s, e, t, bytes);
    }
    let used = ago(s.now - e.item.used_ms);
    let used = if used == "now" {
        "used just now".into()
    } else {
        format!("unused for {used}")
    };
    format!(
        "{}\n{used}, {}",
        tilde(&e.item.path, &s.home),
        e.item.returns()
    )
}

/// How much sits unused for how long. Drag across it: everything from there on is picked.
pub fn ruler(s: &Ui, look: &Look, w: f32) -> El {
    let ages = s.ages();
    let most = ages.iter().copied().max().unwrap_or(0).max(1) as f32;
    let step = w / STOPS.len() as f32;
    let mut bars = row().key("ruler").w_full().h(50.0).items_end();
    for (i, bytes) in ages.iter().enumerate() {
        let on = i >= s.stop;
        // Square roots: a 200 MB stop still shows next to a 20 GB one.
        let h = if *bytes == 0 {
            2.0
        } else {
            4.0 + 30.0 * (*bytes as f32 / most).sqrt()
        };
        bars = bars.child(
            col()
                .key(format!("age-{i}"))
                .w(step)
                .px(1.5)
                .gap(3.0)
                .child(
                    text(if *bytes > 0 {
                        size::human(*bytes)
                    } else {
                        String::new()
                    })
                    .font(body(10.5, 500.0))
                    .color(if on { look.ink } else { look.dim() }),
                )
                .child(el().w_full().h(h).radius(2.0).motion(MOVE).fill(if on {
                    look.ink
                } else {
                    look.ink.alpha(0.18)
                })),
        );
    }
    let mut names = row().w_full().h(16.0);
    for (i, (_, name)) in STOPS.iter().enumerate() {
        let here = i == s.stop;
        names = names.child(
            text(*name)
                .w(step)
                .px(1.5)
                .font(body(11.0, if here { 700.0 } else { 400.0 }))
                .color(if here { look.ink } else { look.dim() }),
        );
    }
    let drag = move |s: &mut Ui, d: &mut Drag, _: &mut Tx| {
        if d.phase != Press::Up {
            let at = (d.x / step).floor().max(0.0) as usize;
            if at != s.stop || d.phase == Press::Down {
                s.set_stop(at);
            }
        }
    };
    col()
        .w_full()
        .pt(12.0)
        .gap(6.0)
        .child(
            row()
                .w_full()
                .px(1.5)
                .child(
                    text(format!("Unused for {} or more", STOPS[s.stop].1))
                        .font(body(12.5, 600.0))
                        .color(look.ink),
                )
                .child(spacer())
                .child(match s.recent() {
                    (0, _) => el(),
                    (n, bytes) => text(format!(
                        "{n} more recent in the list, {}",
                        size::human(bytes)
                    ))
                    .font(body(12.5, 400.0))
                    .color(look.dim()),
                }),
        )
        .child(
            col()
                .key("ages")
                .w_full()
                .gap(4.0)
                .cursor(Cursor::Pointer)
                .role("slider")
                .label(format!("Unused for at least {}", STOPS[s.stop].1))
                .focusable(true)
                .on_key(|s: &mut Ui, ev: &KeyEvent, _: &mut Tx| {
                    match ev.key {
                        Key::Left => s.set_stop(s.stop.saturating_sub(1)),
                        Key::Right => s.set_stop(s.stop + 1),
                        _ => return false,
                    }
                    true
                })
                .on_drag(drag)
                .child(bars)
                .child(names),
        )
}
