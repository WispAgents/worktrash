//! The foot of the list: the disk before and after, and the one button that matters now.

use rune::{Cursor, El, Spring, col, el, row, spacer, text};
use worktrash::size;

use crate::model::{Phase, Ui};
use crate::theme::{Look, body};
use crate::views::list::quiet_button;

const W: f32 = 368.0;

pub fn foot(s: &Ui, look: &Look) -> El {
    let c = col().w_full().px(20.0).pt(14.0).pb(20.0).gap(12.0).child(
        el().pin(Some(0.0), Some(0.0), Some(0.0), None)
            .h(1.0)
            .fill(look.line()),
    );
    let mut c = c.child(disk(s, look));
    if let Some(n) = &s.notice {
        c = c.child(note(look, n.clone()).key("notice"));
    }
    let finals = s
        .all
        .iter()
        .filter(|e| e.picked && e.item.is_final())
        .count();
    if finals > 0 {
        let what = if finals == 1 {
            "1 simulator is".into()
        } else {
            format!("{finals} simulators are")
        };
        c = c.child(
            note(
                look,
                format!(
                    "{what} deleted at once. The Trash can't hold them, so they can't be put back."
                ),
            )
            .key("finals"),
        );
    }
    let (n, _) = s.picked();
    let (gone, gone_bytes) = s.in_trash();
    let folders = |n: usize| format!("{n} folder{}", if n == 1 { "" } else { "s" });
    match s.phase {
        Phase::Scanning => c.child(main_button(look, "Still looking…", false, |_| {})),
        Phase::Trashing => c.child(main_button(look, "Moving to the Trash…", false, |_| {})),
        Phase::Returning => c.child(main_button(look, "Putting it back…", false, |_| {})),
        Phase::Deleting => c.child(main_button(look, "Deleting…", false, |_| {})),
        Phase::Sure => c
            .child(note(
                look,
                format!("{} leave the Trash and can't come back.", folders(gone)),
            ))
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(side_button(look, "Keep in Trash", |s| {
                        s.phase = Phase::Done
                    }))
                    .child(main_button(look, "Delete for good", true, Ui::delete).grow(1.0)),
            ),
        Phase::Done if n == 0 => c
            .child(note(
                look,
                format!(
                    "{} in the Trash, still taking up space.",
                    size::human(gone_bytes)
                ),
            ))
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(side_button(look, "Put back", Ui::put_back))
                    .child(
                        main_button(look, "Free the space now", true, |s| s.phase = Phase::Sure)
                            .grow(1.0),
                    ),
            ),
        Phase::Ready | Phase::Done => {
            let label = if n == 0 {
                "Pick something".into()
            } else {
                format!("Move {} to Trash", folders(n))
            };
            if let Some(b) = s.last.as_ref().filter(|_| s.phase == Phase::Ready) {
                let bytes = b.moved.iter().map(|m| m.bytes).sum();
                let ago = worktrash::ago(s.now - b.id);
                let when = if ago == "now" {
                    "just now".into()
                } else {
                    format!("{ago} ago")
                };
                c = c.child(
                    row()
                        .w_full()
                        .items_center()
                        .child(note(
                            look,
                            format!(
                                "Last moved {when}: {}, {}",
                                folders(b.moved.len()),
                                size::human(bytes)
                            ),
                        ))
                        .child(spacer())
                        .child(quiet_button(look, "undo-last", "Put back", Ui::put_back)),
                );
            }
            c.child(main_button(look, &label, n > 0, Ui::trash))
        }
    }
}

fn note(look: &Look, s: String) -> El {
    text(s)
        .key("note")
        .font(body(12.5, 400.0))
        .color(look.dim())
        .wrap()
}

/// Used, what goes, and free, to scale.
fn disk(s: &Ui, look: &Look) -> El {
    let Some((free, total)) = s.disk.filter(|d| d.1 > 0) else {
        return el();
    };
    let (_, picked) = s.picked();
    let going = picked + s.in_trash().1;
    let part = |b: u64| (W * (b as f32 / total as f32)).clamp(0.0, W);
    let free_w = part(free);
    let going_w = part(going).min(W - free_w);
    let now = if s.freed > 0 {
        format!(
            "{} free, {} of it from here",
            size::human(free),
            size::human(s.freed)
        )
    } else {
        format!("{} free", size::human(free))
    };
    col()
        .w_full()
        .gap(7.0)
        .child(
            row()
                .w(W)
                .h(8.0)
                .radius(4.0)
                .clip_rounded(4.0)
                .fill(look.well())
                .child(
                    el().w(W - free_w - going_w)
                        .h_full()
                        .fill(look.ink.alpha(0.32))
                        .motion(Spring::SMOOTH),
                )
                .child(
                    el().w(going_w)
                        .h_full()
                        .fill(look.ink)
                        .motion(Spring::SMOOTH),
                ),
        )
        .child(
            row()
                .w_full()
                .child(text(now).font(body(12.0, 400.0)).color(look.dim()))
                .child(spacer())
                .child(if going > 0 {
                    text(format!("{} once emptied", size::human(free + going)))
                        .font(body(12.0, 600.0))
                        .color(look.ink)
                } else {
                    el()
                }),
        )
}

pub fn main_button(look: &Look, label: &str, on: bool, f: fn(&mut Ui)) -> El {
    let b = row()
        .key("go")
        .w_full()
        .h(44.0)
        .radius(10.0)
        .center()
        .child(
            text(label.to_string())
                .font(body(14.5, 650.0))
                .color(if on { look.panel } else { look.dim() }),
        );
    if on {
        b.fill(look.ink)
            .hover(look.panel.alpha(0.12))
            .press_scale(0.98)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .on_press(f)
    } else {
        b.fill(look.well()).disabled(true)
    }
}

fn side_button(look: &Look, label: &str, f: fn(&mut Ui)) -> El {
    row()
        .key(format!("side-{label}"))
        .h(44.0)
        .px(18.0)
        .radius(10.0)
        .center()
        .border(1.5, look.ink.alpha(0.3))
        .hover(look.well())
        .press_scale(0.98)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(f)
        .child(
            text(label.to_string())
                .font(body(14.0, 600.0))
                .color(look.ink),
        )
}
