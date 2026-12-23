//! The list: the same folders by name, each with a checkbox, and why the others stay.

use std::borrow::Cow;

use rune::{Color, Cursor, El, GrowthSpec, ScrollSpec, Tx, col, el, row, spacer, text, text_input};
use rune_kit_core::{Kit, RollingText};
use worktrash::rules::Kind;
use worktrash::sweep::Can;
use worktrash::{ago, size};

use crate::model::{Phase, RowRef, Ui};
use crate::theme::{Look, body, sign};

#[derive(Clone, Copy, PartialEq)]
pub enum Mark {
    Off,
    Some,
    On,
}

pub fn mark(s: &Ui, of: &[usize]) -> Mark {
    match s.picked_in(of).0 {
        0 => Mark::Off,
        n if n == of.len() => Mark::On,
        _ => Mark::Some,
    }
}

pub fn checkbox(m: Mark, fill: Color, ink: Color, look: &Look) -> El {
    let b = el().size(17.0, 17.0).radius(4.5).center();
    match m {
        Mark::Off => b.border(1.5, look.ink.alpha(0.4)),
        Mark::Some => b
            .fill(fill)
            .child(el().size(9.0, 2.0).radius(1.0).fill(ink)),
        Mark::On => b
            .fill(fill)
            .child(text("✓").font(body(12.0, 800.0)).color(ink)),
    }
}

/// Makes `e` the switch for a kind, or for all. With nothing to pick it is off, and its tooltip says why.
pub fn switch(e: El, s: &Ui, kind: Option<Kind>) -> El {
    let e = e.role("checkbox");
    if let Some(why) = s.nothing(kind) {
        return e.checked(false).disabled(true).help(why);
    }
    e.checked(mark(s, &s.listed(kind)) == Mark::On)
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut Ui| {
            let of = s.listed(kind);
            s.flip(&of);
        })
}

/// The box of a switch, faint when it's off.
pub fn switch_box(s: &Ui, look: &Look, kind: Option<Kind>) -> El {
    if s.nothing(kind).is_some() {
        return el()
            .size(17.0, 17.0)
            .radius(4.5)
            .border(1.5, look.ink.alpha(0.16));
    }
    let (fill, ink) = kind.map_or((look.ink, look.panel), |k| (look.kind(k), look.on_kind(k)));
    checkbox(mark(s, &s.listed(kind)), fill, ink, look)
}

/// The colour of a switch's words.
pub fn switch_ink(s: &Ui, look: &Look, kind: Option<Kind>) -> Color {
    if s.nothing(kind).is_some() {
        look.ink.alpha(0.42)
    } else {
        look.ink
    }
}

/// `48,640`
pub fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The number this is all about, select all, and find.
pub fn header(s: &Ui, look: &Look) -> El {
    let all = s.listed(None);
    let (n, bytes) = s.picked();
    let (gone, gone_bytes) = s.in_trash();
    let trashed = n == 0 && gone > 0;
    let number = size::human(if trashed { gone_bytes } else { bytes });
    let line = match s.phase {
        _ if trashed => format!(
            "in the Trash, {gone} folder{}",
            if gone == 1 { "" } else { "s" }
        ),
        Phase::Scanning => format!("so far, {} folders read", thousands(s.read)),
        _ => format!("picked, {n} of {} folders", all.len().max(n)),
    };
    let rolling = RollingText::new("sum", number)
        .font(sign(60.0))
        .color(look.ink)
        .build(&Kit::neutral(look.dark));
    let finding = !s.find.text.is_empty();
    col()
        .w_full()
        .px(20.0)
        .pt(18.0)
        .pb(12.0)
        .gap(2.0)
        .window_drag()
        .child(
            row()
                .w_full()
                .child(rolling)
                .child(spacer())
                .child(quiet_button(
                    look,
                    "settings",
                    "Settings",
                    Ui::open_settings,
                )),
        )
        .child(text(line).font(body(13.0, 400.0)).color(look.dim()))
        .child(
            row()
                .w_full()
                .pt(14.0)
                .items_center()
                .gap(12.0)
                .child(
                    switch(row().key("select-all"), s, None)
                        .gap(9.0)
                        .items_center()
                        .child(switch_box(s, look, None))
                        .child(
                            text(if finding {
                                "Select these"
                            } else {
                                "Select all"
                            })
                            .font(body(13.0, 600.0))
                            .color(switch_ink(s, look, None)),
                        ),
                )
                .child(spacer())
                .child(
                    row()
                        .w(186.0)
                        .h(28.0)
                        .px(10.0)
                        .radius(7.0)
                        .fill(look.well())
                        .items_center()
                        .child(
                            text_input(&s.find, body(13.0, 400.0))
                                .key("find")
                                .grow(1.0)
                                .placeholder("Find a folder", look.dim())
                                .on_edit(|s: &mut Ui| &mut s.find)
                                .on_input_change(|s: &mut Ui, _: &mut Tx| s.arrange()),
                        ),
                ),
        )
}

/// Words that can be clicked, where a button would be too loud.
pub fn quiet_button(look: &Look, key: &str, label: &str, f: fn(&mut Ui)) -> El {
    text(label.to_string())
        .key(key.to_string())
        .font(body(12.5, 600.0))
        .color(look.dim())
        .role("button")
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(f)
}

pub fn list(s: &Ui, look: &Look) -> El {
    let look = *look;
    let rows = col()
        .key("rows")
        .w_full()
        .py(6.0)
        .growth(GrowthSpec::default())
        .scroll_anchor_off_top()
        .virtual_rows(
            s.rows.len(),
            48.0,
            |s: &Ui, i| match s.rows.get(i) {
                Some(RowRef::Head(k)) => Cow::Borrowed(k.id()),
                Some(RowRef::Item(n) | RowRef::Stay(n)) => Cow::Borrowed(s.all[*n].key.as_str()),
                Some(RowRef::StayHead) => Cow::Borrowed("staying"),
                None => Cow::Owned(format!("none-{i}")),
            },
            move |s: &Ui, i| match s.rows.get(i) {
                Some(RowRef::Head(k)) => head(s, &look, *k),
                Some(RowRef::Item(n)) => item(s, &look, *n),
                Some(RowRef::StayHead) => stay_head(s, &look),
                Some(RowRef::Stay(n)) => stay(s, &look, *n),
                None => el(),
            },
        );
    col()
        .key("list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(rows)
}

fn head(s: &Ui, look: &Look, k: Kind) -> El {
    let of = s.listed(Some(k));
    let (n, bytes) = s.picked_in(&of);
    let kind = Some(k);
    switch(row().key(format!("head-{}", k.id())), s, kind)
        .w_full()
        .h(44.0)
        .px(20.0)
        .pt(8.0)
        .gap(11.0)
        .items_center()
        .child(switch_box(s, look, kind))
        .child(
            text(k.title())
                .font(sign(18.0))
                .color(switch_ink(s, look, kind)),
        )
        .child(spacer())
        .child(
            text(if n == 0 {
                let all = of.iter().map(|&n| s.all[n].item.bytes).sum();
                format!(
                    "{} folder{}, {}",
                    of.len(),
                    if of.len() == 1 { "" } else { "s" },
                    size::human(all)
                )
            } else {
                format!("{n} of {} picked, {}", of.len(), size::human(bytes))
            })
            .font(body(12.0, 400.0))
            .color(look.dim()),
        )
}

fn item(s: &Ui, look: &Look, n: usize) -> El {
    let e = &s.all[n];
    let i = &e.item;
    let folder = i
        .path
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    let under = match (&e.refused, i.can(), i.kind) {
        (Some(why), _, _) => format!("stayed: {why}"),
        (_, Can::InUse, Kind::Shared) => format!("in use, {}", i.returns()),
        (_, Can::InUse, _) => format!("{folder}, in use"),
        (_, Can::Ask, _) => format!("{}, {}", i.tech, i.why()),
        (_, _, Kind::Trim) => "nothing built lately uses them".into(),
        (_, _, Kind::Shared) => format!("{}, {}", i.tech, i.returns()),
        (_, _, Kind::Worktree) => i.why().into(),
        _ => format!("{folder}, {}", i.returns()),
    };
    let m = if e.picked { Mark::On } else { Mark::Off };
    let pointed = s.hover == Some(n);
    let path = i.path.clone();
    row()
        .key(format!("row-{}", e.key))
        .w_full()
        .h(48.0)
        .px(20.0)
        .gap(11.0)
        .items_center()
        .fill(if pointed {
            look.well()
        } else {
            Color::TRANSPARENT
        })
        .hover(look.ink.alpha(0.05))
        .hover_group()
        .cursor(Cursor::Pointer)
        .role("checkbox")
        .checked(e.picked)
        .focusable(true)
        .on_hover_change(move |s: &mut Ui, over: bool, _: &mut Tx| {
            if over {
                s.hover = Some(n);
            } else if s.hover == Some(n) {
                s.hover = None;
            }
        })
        .on_press(move |s: &mut Ui| s.toggle(n))
        .child(checkbox(m, look.kind(i.kind), look.on_kind(i.kind), look))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(i.name.clone())
                        .font(body(13.0, 550.0))
                        .color(look.ink)
                        .truncate_middle(),
                )
                .child(
                    text(under)
                        .font(body(11.5, 400.0))
                        .color(look.dim())
                        .truncate(),
                ),
        )
        .child(
            text("Keep")
                .key(format!("keep-{}", e.key))
                .font(body(11.5, 600.0))
                .color(look.ink)
                .group_opacity(0.0, 1.0)
                .help("Always keep it, and don't list it any more")
                .on_press(move |s: &mut Ui| s.keep(n, true)),
        )
        .child(
            text("Show")
                .key(format!("show-{}", e.key))
                .font(body(11.5, 600.0))
                .color(look.ink)
                .group_opacity(0.0, 1.0)
                .help("Show it in Finder")
                .on_press(move |_: &mut Ui, tx: &mut Tx| {
                    let _ = tx.reveal_path(&path);
                }),
        )
        .child(
            col()
                .items_end()
                .gap(1.0)
                .child(
                    text(size::human(i.bytes))
                        .font(body(13.0, 550.0))
                        .color(look.ink),
                )
                .child(
                    text(ago(s.now - i.used_ms))
                        .font(body(11.5, 400.0))
                        .color(look.dim()),
                ),
        )
}

fn stay_head(s: &Ui, look: &Look) -> El {
    let (n, bytes) = s.stay();
    row()
        .key("stay-head")
        .w_full()
        .h(50.0)
        .px(20.0)
        .pt(8.0)
        .items_center()
        .cursor(Cursor::Pointer)
        .role("button")
        .on_press(|s: &mut Ui| {
            s.show_stay = !s.show_stay;
            s.arrange();
        })
        .child(
            text(format!("{n} stay, {}", size::human(bytes)))
                .font(body(13.0, 600.0))
                .color(look.dim()),
        )
        .child(spacer())
        .child(
            text(if s.show_stay { "Hide" } else { "Why?" })
                .font(body(12.0, 600.0))
                .color(look.ink),
        )
}

fn stay(s: &Ui, look: &Look, n: usize) -> El {
    let i = &s.all[n].item;
    row()
        .key(format!("stay-{}", s.all[n].key))
        .w_full()
        .h(40.0)
        .px(20.0)
        .gap(12.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(i.name.clone())
                        .font(body(12.5, 500.0))
                        .color(look.dim())
                        .truncate(),
                )
                .child(
                    text(i.why().to_string())
                        .font(body(11.5, 400.0))
                        .color(look.dim())
                        .truncate(),
                ),
        )
        .child(if s.cfg.keep.contains(&i.path) {
            text("Don't keep")
                .key(format!("unkeep-{}", s.all[n].key))
                .font(body(11.5, 600.0))
                .color(look.ink)
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut Ui| s.keep(n, false))
        } else {
            el()
        })
        .child(
            text(size::human(i.bytes))
                .font(body(12.0, 400.0))
                .color(look.dim()),
        )
}
