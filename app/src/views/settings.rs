//! The settings, in the list's place. Each change is saved as it's made, in the file the command line
//! reads too.

use std::path::PathBuf;

use rune::{Cursor, El, FileDialogOptions, ScrollSpec, Tx, col, el, row, spacer, text};
use worktrash::config::{Config, Every};
use worktrash::tilde;

use crate::model::Ui;
use crate::theme::{Look, body, sign};
use crate::views::foot::main_button;
use crate::views::list::{Mark, checkbox};

pub fn settings(s: &Ui, look: &Look) -> El {
    let c = &s.cfg;
    let home = worktrash::home().unwrap_or_else(|| s.root.clone());
    let folders = if c.folders.is_empty() {
        vec![home]
    } else {
        c.folders.clone()
    };
    let every = c.schedule.every;
    let mut auto = section(look, "Clean up by itself").child(choice(
        look,
        "every",
        &[
            ("Off", None),
            ("Daily", Some(Every::Day)),
            ("Weekly", Some(Every::Week)),
            ("Monthly", Some(Every::Month)),
        ],
        every,
        |c, v| c.schedule.every = v,
    ));
    if every.is_some() {
        auto = auto
            .child(choice(
                look,
                "does",
                &[("Only tell me", false), ("Move to the Trash", true)],
                c.schedule.clean,
                |c, v| c.schedule.clean = v,
            ))
            .child(label(look, "What nobody used for"))
            .child(choice(
                look,
                "unused",
                &[
                    ("30 days", 30),
                    ("60 days", 60),
                    ("90 days", 90),
                    ("180 days", 180),
                ],
                c.schedule.old_days as i64,
                |c, v| c.schedule.old_days = v as f64,
            ))
            .child(label(look, "When the disk has"))
            .child(choice(
                look,
                "below",
                &[("Any space", 0), ("Under 20% free", 20), ("Under 10%", 10)],
                c.schedule.below,
                |c, v| c.schedule.below = v,
            ));
    }
    let parts = col()
        .w_full()
        .px(20.0)
        .pb(20.0)
        .gap(26.0)
        .child(
            section(look, "Look in")
                .children(folders.iter().enumerate().map(|(n, p)| {
                    path(s, look, "folder", n, p, !c.folders.is_empty(), |c, p| {
                        c.folders.retain(|f| f != p);
                    })
                }))
                .child(add(look, "add-folder", |c, p| {
                    if !c.folders.contains(&p) {
                        c.folders.push(p);
                    }
                })),
        )
        .child(section(look, "How many folders deep").child(choice(
            look,
            "depth",
            &[("5", 5), ("8", 8), ("12", 12), ("20", 20)],
            c.depth,
            |c, v| c.depth = v,
        )))
        .child(
            section(look, "In use when touched in the last").child(choice(
                look,
                "idle",
                &[("Day", 1), ("3 days", 3), ("Week", 7)],
                c.idle_days as i64,
                |c, v| c.idle_days = v as f64,
            )),
        )
        .child(
            section(look, "Shared by all projects").child(
                row()
                    .key("shared")
                    .w_full()
                    .gap(11.0)
                    .role("checkbox")
                    .checked(c.shared)
                    .cursor(Cursor::Pointer)
                    .focusable(true)
                    .on_press(|s: &mut Ui| s.change(|c| c.shared = !c.shared))
                    .child(checkbox(
                        if c.shared { Mark::On } else { Mark::Off },
                        look.ink,
                        look.panel,
                        look,
                    ))
                    .child(
                        text("Also list package caches, simulators and emulators")
                            .font(body(13.0, 500.0))
                            .color(look.ink),
                    ),
            ),
        )
        .child(auto)
        .child(
            section(look, "Always keep")
                .children(c.keep.iter().enumerate().map(|(n, p)| {
                    path(s, look, "keep", n, p, true, |c, p| {
                        c.keep.retain(|k| k != p);
                    })
                }))
                .child(add(look, "add-keep", |c, p| {
                    if !c.keep.contains(&p) {
                        c.keep.push(p);
                    }
                })),
        );
    let mut foot = col().w_full().px(20.0).pt(14.0).pb(20.0).gap(12.0);
    if let Some(n) = &s.notice {
        foot = foot.child(
            text(n.clone())
                .key("notice")
                .font(body(12.5, 400.0))
                .color(look.dim())
                .wrap(),
        );
    }
    col()
        .w_full()
        .h_full()
        .child(
            row()
                .w_full()
                .px(20.0)
                .pt(22.0)
                .pb(16.0)
                .window_drag()
                .child(text("Settings").font(sign(28.0)).color(look.ink)),
        )
        .child(
            col()
                .key("settings-list")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(parts),
        )
        .child(el().w_full().h(1.0).fill(look.line()))
        .child(foot.child(main_button(look, "Done", true, Ui::close_settings)))
}

fn section(look: &Look, title: &str) -> El {
    col().w_full().gap(9.0).child(
        text(title.to_string())
            .font(body(13.0, 650.0))
            .color(look.ink),
    )
}

fn label(look: &Look, s: &str) -> El {
    text(s.to_string())
        .font(body(12.0, 400.0))
        .color(look.dim())
}

/// One of a few, side by side. A value set by hand in the file may be none of them.
fn choice<T: Copy + PartialEq + 'static>(
    look: &Look,
    key: &str,
    of: &[(&str, T)],
    now: T,
    set: fn(&mut Config, T),
) -> El {
    let mut r = row()
        .w_full()
        .h(30.0)
        .px(2.0)
        .py(2.0)
        .radius(8.0)
        .fill(look.well());
    for (name, v) in of {
        let (on, v) = (*v == now, *v);
        r = r.child(
            row()
                .key(format!("{key}-{name}"))
                .grow(1.0)
                .h_full()
                .radius(6.0)
                .center()
                .role("radio")
                .checked(on)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .fill(if on { look.ink } else { look.ink.alpha(0.0) })
                .on_press(move |s: &mut Ui| s.change(|c| set(c, v)))
                .child(
                    text((*name).to_string())
                        .font(body(12.0, if on { 650.0 } else { 500.0 }))
                        .color(if on { look.panel } else { look.ink }),
                ),
        );
    }
    r
}

fn path(
    s: &Ui,
    look: &Look,
    key: &str,
    n: usize,
    p: &std::path::Path,
    goes: bool,
    drop: fn(&mut Config, &PathBuf),
) -> El {
    let own = p.to_path_buf();
    let r = row()
        .key(format!("{key}-{n}"))
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            text(tilde(p, &s.home))
                .font(body(13.0, 500.0))
                .color(look.ink)
                .truncate_middle(),
        )
        .child(spacer());
    if !goes {
        return r;
    }
    r.child(
        text("Remove")
            .key(format!("drop-{key}-{n}"))
            .font(body(12.0, 600.0))
            .color(look.dim())
            .role("button")
            .cursor(Cursor::Pointer)
            .focusable(true)
            .on_press(move |s: &mut Ui| s.change(|c| drop(c, &own))),
    )
}

fn add(look: &Look, key: &str, put: fn(&mut Config, PathBuf)) -> El {
    text("Add a folder…")
        .key(key.to_string())
        .font(body(12.5, 600.0))
        .color(look.dim())
        .role("button")
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(move |_: &mut Ui, tx: &mut Tx| {
            tx.open_folder(
                FileDialogOptions::default(),
                move |s: &mut Ui, r, _: &mut Tx| match r {
                    Ok(Some(p)) => s.change(|c| put(c, worktrash::git::canon(&p))),
                    Ok(None) => {}
                    Err(e) => s.notice = Some(e.to_string()),
                },
            );
        })
}
