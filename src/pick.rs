//! The picker: every folder that can go, grouped by kind, each with a checkbox. `Picker` is the whole
//! behaviour, without a terminal; `run` draws it and feeds it keys.

use std::io::Write;

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::style::{Attribute, Color, Print, ResetColor, SetAttribute, SetForegroundColor};
use crossterm::{cursor, execute, queue, terminal};

use crate::print::count;
use worktrash::rules::Kind;
use worktrash::sweep::{Can, Item};
use worktrash::{ago, size, tilde};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    Head(Kind),
    Item(usize),
}

#[derive(Debug, PartialEq, Eq)]
enum Next {
    Stay,
    Quit,
    Go,
}

struct Picker<'a> {
    /// What may go; what holds work isn't here.
    items: Vec<&'a Item>,
    picked: Vec<bool>,
    lines: Vec<Line>,
    at: usize,
    top: usize,
    filter: String,
    typing: bool,
    /// Enter was pressed: the footer asks once more.
    asking: bool,
    now: i64,
    old_ms: i64,
}

impl<'a> Picker<'a> {
    fn new(all: &'a [Item], now: i64, old_ms: i64) -> Self {
        let items: Vec<&Item> = all.iter().filter(|i| i.can != Can::Stay).collect();
        let mut p = Picker {
            picked: items.iter().map(|i| i.suggested(now, old_ms)).collect(),
            items,
            lines: Vec::new(),
            at: 0,
            top: 0,
            filter: String::new(),
            typing: false,
            asking: false,
            now,
            old_ms,
        };
        p.arrange();
        p
    }

    /// Rebuilds the lines for the filter: each kind's header, then its folders, biggest first.
    fn arrange(&mut self) {
        let f = self.filter.to_lowercase();
        self.lines.clear();
        for kind in Kind::ALL {
            let of: Vec<usize> = (0..self.items.len())
                .filter(|&n| {
                    let i = self.items[n];
                    i.kind == kind
                        && (f.is_empty()
                            || i.path.to_string_lossy().to_lowercase().contains(&f)
                            || i.tech.to_lowercase().contains(&f))
                })
                .collect();
            if !of.is_empty() {
                self.lines.push(Line::Head(kind));
                self.lines.extend(of.into_iter().map(Line::Item));
            }
        }
        self.at = self.at.min(self.lines.len().saturating_sub(1));
    }

    /// The folders in view, of one kind or of all.
    fn shown(&self, kind: Option<Kind>) -> Vec<usize> {
        self.lines
            .iter()
            .filter_map(|l| match l {
                Line::Item(n) if kind.is_none_or(|k| self.items[*n].kind == k) => Some(*n),
                _ => None,
            })
            .collect()
    }

    /// Picks all of them, or drops them all when they already are. What's in use is only picked by hand.
    fn flip(&mut self, of: &[usize]) {
        let free: Vec<usize> = of
            .iter()
            .copied()
            .filter(|&n| self.items[n].can == Can::Go)
            .collect();
        let on = !free.iter().all(|&n| self.picked[n]);
        for &n in if on { &free } else { of } {
            self.picked[n] = on;
        }
    }

    fn sum(&self, of: &[usize]) -> (usize, u64) {
        of.iter()
            .filter(|&&n| self.picked[n])
            .fold((0, 0), |(c, b), &n| (c + 1, b + self.items[n].bytes))
    }

    fn total(&self) -> (usize, u64) {
        self.sum(&(0..self.items.len()).collect::<Vec<_>>())
    }

    fn key(&mut self, k: KeyEvent) -> Next {
        if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {
            return Next::Quit;
        }
        if self.typing {
            match k.code {
                KeyCode::Enter => self.typing = false,
                KeyCode::Esc => {
                    self.typing = false;
                    self.filter.clear();
                }
                KeyCode::Backspace => {
                    self.filter.pop();
                }
                KeyCode::Char(c) => self.filter.push(c),
                _ => return Next::Stay,
            }
            self.arrange();
            return Next::Stay;
        }
        if self.asking {
            self.asking = false;
            return match k.code {
                KeyCode::Char('y' | 'Y') | KeyCode::Enter => Next::Go,
                _ => Next::Stay,
            };
        }
        let last = self.lines.len().saturating_sub(1);
        match k.code {
            KeyCode::Down | KeyCode::Char('j') => self.at = (self.at + 1).min(last),
            KeyCode::Up | KeyCode::Char('k') => self.at = self.at.saturating_sub(1),
            KeyCode::PageDown => self.at = (self.at + 15).min(last),
            KeyCode::PageUp => self.at = self.at.saturating_sub(15),
            KeyCode::Home | KeyCode::Char('g') => self.at = 0,
            KeyCode::End | KeyCode::Char('G') => self.at = last,
            KeyCode::Char(' ') => match self.lines.get(self.at) {
                Some(Line::Head(k)) => self.flip(&self.shown(Some(*k))),
                Some(Line::Item(n)) => {
                    self.picked[*n] = !self.picked[*n];
                    self.at = (self.at + 1).min(last);
                }
                None => {}
            },
            KeyCode::Char('a') => self.flip(&self.shown(None)),
            KeyCode::Char('n') => self.picked.fill(false),
            KeyCode::Char('o') => {
                for (on, i) in self.picked.iter_mut().zip(&self.items) {
                    *on = i.suggested(self.now, self.old_ms);
                }
            }
            KeyCode::Char('/') => self.typing = true,
            KeyCode::Enter => self.asking = self.total().0 > 0,
            KeyCode::Esc if !self.filter.is_empty() => {
                self.filter.clear();
                self.arrange();
            }
            KeyCode::Char('q') | KeyCode::Esc => return Next::Quit,
            _ => {}
        }
        Next::Stay
    }

    fn draw(
        &mut self,
        out: &mut impl Write,
        home: &str,
        w: usize,
        h: usize,
    ) -> std::io::Result<()> {
        let room = h.saturating_sub(5).max(1);
        self.top = self.top.min(self.at);
        if self.at >= self.top + room {
            self.top = self.at + 1 - room;
        }
        let (n, bytes) = self.total();
        queue!(out, cursor::MoveTo(0, 0))?;
        row(
            out,
            w,
            &[
                (Style::Bold, format!(" {}", size::human(bytes))),
                (
                    Style::Plain,
                    format!(" picked, {} of {}", n, self.items.len()),
                ),
            ],
        )?;
        row(out, w, &[])?;
        let biggest = self.items.iter().map(|i| i.bytes).max().unwrap_or(1);
        for l in 0..room {
            let n = self.top + l;
            match self.lines.get(n) {
                Some(Line::Head(k)) => self.head(out, w, *k, n == self.at)?,
                Some(Line::Item(i)) => self.item(out, w, *i, n == self.at, biggest, home)?,
                None => row(out, w, &[])?,
            }
        }
        row(out, w, &[(Style::Dim, format!(" {}", self.detail(home)))])?;
        let (style, foot) = if self.asking {
            (
                Style::Bold,
                format!(
                    " Move {} ({}) to the Trash?  enter yes   any other key no",
                    count(n, "folder"),
                    size::human(bytes)
                ),
            )
        } else if self.typing {
            (Style::Bold, format!(" find: {}_", self.filter))
        } else {
            (
                Style::Dim,
                " space pick   a all   n none   o old ones   / find   enter move to Trash   q quit"
                    .into(),
            )
        };
        row(out, w, &[])?;
        // The last line is left without a line break, or the screen scrolls.
        queue!(out, terminal::Clear(terminal::ClearType::CurrentLine))?;
        paint(out, style, &clip(&foot, w))?;
        queue!(out, terminal::Clear(terminal::ClearType::FromCursorDown))?;
        out.flush()
    }

    fn head(&self, out: &mut impl Write, w: usize, k: Kind, here: bool) -> std::io::Result<()> {
        let of = self.shown(Some(k));
        let (n, bytes) = self.sum(&of);
        let mark = match n {
            0 => "[ ]",
            n if n == of.len() => "[x]",
            _ => "[-]",
        };
        row(
            out,
            w,
            &[
                (Style::Here, pointer(here)),
                (Style::Bold, format!("{mark} {:<14}", k.title())),
                (
                    Style::Dim,
                    format!("{n} of {} picked, {}", of.len(), size::human(bytes)),
                ),
            ],
        )
    }

    fn item(
        &self,
        out: &mut impl Write,
        w: usize,
        n: usize,
        here: bool,
        biggest: u64,
        home: &str,
    ) -> std::io::Result<()> {
        let i = self.items[n];
        let on = self.picked[n];
        let note = if i.why.is_empty() { i.tech } else { &i.why };
        row(
            out,
            w,
            &[
                (Style::Here, pointer(here)),
                (
                    if on { Style::On } else { Style::Dim },
                    format!(
                        "  {} {:>7} ",
                        if on { "[x]" } else { "[ ]" },
                        size::human(i.bytes)
                    ),
                ),
                (
                    if on { Style::On } else { Style::Dim },
                    format!("{:<8} ", bar(i.bytes, biggest)),
                ),
                (Style::Dim, format!("{:>5}  ", ago(self.now - i.used_ms))),
                (Style::Plain, format!("{:<26} ", clip(note, 26))),
                (
                    if here { Style::Bold } else { Style::Plain },
                    tilde(&i.path, home),
                ),
            ],
        )
    }

    /// The line under the list: what the pointed one is and how it comes back.
    fn detail(&self, home: &str) -> String {
        match self.lines.get(self.at) {
            Some(Line::Item(n)) => {
                let i = self.items[*n];
                format!("{}  {}", tilde(&i.path, home), i.returns())
            }
            Some(Line::Head(k)) => format!("space picks all {}", k.title().to_lowercase()),
            None => "nothing matches".into(),
        }
    }
}

#[derive(Clone, Copy)]
enum Style {
    Plain,
    Bold,
    Dim,
    On,
    Here,
}

fn pointer(here: bool) -> String {
    if here { "> ".into() } else { "  ".into() }
}

/// One to eight blocks: how big it is next to the biggest.
fn bar(bytes: u64, biggest: u64) -> String {
    let n = usize::try_from(bytes.saturating_mul(8).div_ceil(biggest.max(1))).unwrap_or(8);
    "■".repeat(n.clamp(1, 8))
}

fn clip(s: &str, w: usize) -> String {
    if w == 0 {
        String::new()
    } else if s.chars().count() <= w {
        s.to_string()
    } else {
        s.chars().take(w.saturating_sub(1)).chain(['…']).collect()
    }
}

/// One line of the screen, cut at its width so nothing wraps.
fn row(out: &mut impl Write, w: usize, parts: &[(Style, String)]) -> std::io::Result<()> {
    queue!(out, terminal::Clear(terminal::ClearType::CurrentLine))?;
    let mut left = w;
    for (style, text) in parts {
        let t = clip(text, left);
        left = left.saturating_sub(t.chars().count());
        paint(out, *style, &t)?;
    }
    queue!(out, Print("\r\n"))
}

fn paint(out: &mut impl Write, style: Style, text: &str) -> std::io::Result<()> {
    match style {
        Style::Plain => {}
        Style::Bold => queue!(out, SetAttribute(Attribute::Bold))?,
        Style::Dim => queue!(out, SetAttribute(Attribute::Dim))?,
        Style::On => queue!(out, SetForegroundColor(Color::Green))?,
        Style::Here => queue!(out, SetForegroundColor(Color::Yellow))?,
    }
    // A path may hold control characters; they'd move the cursor.
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    queue!(out, Print(text), SetAttribute(Attribute::Reset), ResetColor)
}

/// Shows the picker. None: the user left without choosing.
pub fn run(all: &[Item], home: &str, now: i64, old_ms: i64) -> std::io::Result<Option<Vec<Item>>> {
    let mut p = Picker::new(all, now, old_ms);
    let mut out = std::io::stdout();
    terminal::enable_raw_mode()?;
    execute!(out, terminal::EnterAlternateScreen, cursor::Hide)?;
    let end = (|| {
        loop {
            let (w, h) = terminal::size()?;
            p.draw(&mut out, home, w.into(), h.into())?;
            let Event::Key(k) = event::read()? else {
                continue;
            };
            if k.kind == KeyEventKind::Release {
                continue;
            }
            match p.key(k) {
                Next::Stay => {}
                Next::Quit => return Ok(None),
                Next::Go => {
                    let picked = p.items.iter().zip(&p.picked);
                    return Ok(Some(
                        picked
                            .filter(|(_, on)| **on)
                            .map(|(i, _)| (*i).clone())
                            .collect(),
                    ));
                }
            }
        }
    })();
    execute!(out, cursor::Show, terminal::LeaveAlternateScreen)?;
    terminal::disable_raw_mode()?;
    end
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use worktrash::folders::Folder;
    use worktrash::policy::DAY_MS;
    use worktrash::rules::RULES;
    use worktrash::sweep::Source;

    const NOW: i64 = 1000 * DAY_MS;

    fn item(path: &str, kind: Kind, bytes: u64, days: i64, can: Can) -> Item {
        Item {
            kind,
            path: path.into(),
            name: path.into(),
            tech: "Node",
            bytes,
            used_ms: NOW - days * DAY_MS,
            can,
            why: String::new(),
            back: "npm install".into(),
            source: Source::Folder(Folder {
                path: path.into(),
                rule: &RULES[0],
                project: PathBuf::new(),
                repo: None,
                bytes,
                used_ms: 0,
                touched_ms: 0,
            }),
        }
    }

    fn some() -> Vec<Item> {
        vec![
            item("/a/node_modules", Kind::Deps, 900, 90, Can::Go),
            item("/b/node_modules", Kind::Deps, 500, 3, Can::Go),
            item("/c/node_modules", Kind::Deps, 300, 0, Can::InUse),
            item("/a/dist", Kind::Build, 100, 90, Can::Go),
            item("/w", Kind::Worktree, 700, 90, Can::Stay),
        ]
    }

    fn press(p: &mut Picker, keys: &str) -> Next {
        let mut last = Next::Stay;
        for c in keys.chars() {
            let code = match c {
                '\n' => KeyCode::Enter,
                c => KeyCode::Char(c),
            };
            last = p.key(KeyEvent::new(code, KeyModifiers::NONE));
        }
        last
    }

    #[test]
    fn it_starts_with_the_old_ones_and_hides_what_holds_work() {
        let all = some();
        let p = Picker::new(&all, NOW, 30 * DAY_MS);
        assert_eq!(p.picked, [true, false, false, true]);
        assert_eq!(p.total(), (2, 1000));
    }

    #[test]
    fn all_picks_everything_but_what_is_in_use_and_again_drops_it() {
        let all = some();
        let mut p = Picker::new(&all, NOW, 30 * DAY_MS);
        press(&mut p, "a");
        assert_eq!(p.picked, [true, true, false, true]);
        press(&mut p, "a");
        assert_eq!(p.total(), (0, 0));
        press(&mut p, "o");
        assert_eq!(p.picked, [true, false, false, true]);
        press(&mut p, "n");
        assert_eq!(p.total(), (0, 0));
    }

    #[test]
    fn space_on_a_header_picks_its_kind_and_on_a_line_only_that() {
        let all = some();
        let mut p = Picker::new(&all, NOW, 30 * DAY_MS);
        press(&mut p, "n ");
        assert_eq!(
            p.picked,
            [true, true, false, false],
            "the Dependencies header"
        );
        press(&mut p, "jjj ");
        assert!(p.picked[2], "in use, but asked for by hand");
    }

    #[test]
    fn find_narrows_what_all_picks() {
        let all = some();
        let mut p = Picker::new(&all, NOW, 30 * DAY_MS);
        press(&mut p, "n/DIST\na");
        assert_eq!(p.picked, [false, false, false, true]);
    }

    #[test]
    fn enter_asks_first_and_needs_something_picked() {
        let all = some();
        let mut p = Picker::new(&all, NOW, 30 * DAY_MS);
        assert_eq!(press(&mut p, "\n"), Next::Stay);
        assert_eq!(press(&mut p, "x"), Next::Stay, "any other key is a no");
        assert_eq!(press(&mut p, "\ny"), Next::Go);
        press(&mut p, "n\n");
        assert!(!p.asking);
        assert_eq!(press(&mut p, "q"), Next::Quit);
    }

    #[test]
    fn it_draws_at_any_size() {
        let all = some();
        let mut p = Picker::new(&all, NOW, 30 * DAY_MS);
        for (w, h) in [(120, 30), (20, 4), (1, 1), (0, 0)] {
            let mut out = Vec::new();
            p.draw(&mut out, "/", w, h).expect("draws");
        }
    }
}
