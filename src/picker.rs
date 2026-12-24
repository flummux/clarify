//! The picker's screen and keys.

use crate::flummux::{self, Action, Session, SortBy};
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    execute, queue,
    style::{Attribute, Print, SetAttribute},
    terminal::{
        self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode,
        enable_raw_mode,
    },
};
use std::io::{self, Write};

/// Menu rows before the stored sessions: "Ephemeral" and "Stored".
const NEW_ROWS: usize = 2;
const SHORTCUTS: [char; 10] = ['1', '2', '3', '4', '5', '6', '7', '8', '9', '0'];
/// Screen rows that are not stored sessions, with the name box open.
const OTHER_ROWS: usize = 12;
const BOX_WIDTH: usize = 34;

/// Puts the terminal into raw mode on the alternate screen; restores it on drop.
struct TermGuard;

impl TermGuard {
    fn new() -> io::Result<Self> {
        enable_raw_mode()?;
        let guard = TermGuard;
        execute!(io::stdout(), EnterAlternateScreen, Hide)?;
        Ok(guard)
    }
}

impl Drop for TermGuard {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), LeaveAlternateScreen, Show);
        let _ = disable_raw_mode();
    }
}

enum Mode {
    Menu,
    /// Typing a name: for a new stored session, or for the selected one.
    Name {
        rename: bool,
        buf: String,
    },
    /// Asking whether to kill the selected session.
    Kill,
}

enum Outcome {
    Continue,
    Quit,
    Launch(Action),
}

struct Picker {
    sort: SortBy,
    stored: Vec<Session>,
    /// Names the hidden ephemeral sessions hold.
    taken: Vec<String>,
    cursor: usize,
    mode: Mode,
    status: Option<String>,
}

/// Run the picker. `None` means the user quit without choosing.
pub fn pick(sort: SortBy) -> io::Result<Option<Action>> {
    let mut picker = Picker::new(sort);
    picker.refresh();
    let _guard = TermGuard::new()?;
    loop {
        picker.draw()?;
        // Anything else, such as a resize, just redraws.
        if let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
        {
            match picker.on_key(key) {
                Outcome::Continue => {}
                Outcome::Quit => return Ok(None),
                Outcome::Launch(action) => return Ok(Some(action)),
            }
        }
    }
}

impl Picker {
    fn new(sort: SortBy) -> Self {
        Picker {
            sort,
            stored: Vec::new(),
            taken: Vec::new(),
            cursor: 0,
            mode: Mode::Menu,
            status: None,
        }
    }

    fn refresh(&mut self) {
        match flummux::list_sessions(self.sort) {
            Ok(sessions) => {
                let (ephemeral, stored): (Vec<_>, _) =
                    sessions.into_iter().partition(|s| s.ephemeral);
                self.taken = ephemeral.into_iter().map(|s| s.name).collect();
                self.stored = stored;
            }
            Err(e) => self.status = Some(e),
        }
        self.cursor = self.cursor.min(self.last_row());
    }

    fn last_row(&self) -> usize {
        NEW_ROWS + self.stored.len() - 1
    }

    fn selected(&self) -> Option<&Session> {
        self.stored.get(self.cursor.checked_sub(NEW_ROWS)?)
    }

    fn on_key(&mut self, key: KeyEvent) -> Outcome {
        self.status = None;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl {
            return match key.code {
                KeyCode::Char('c') => Outcome::Quit,
                _ => Outcome::Continue,
            };
        }
        match self.mode {
            Mode::Menu => self.on_menu_key(key.code),
            Mode::Name { .. } => self.on_name_key(key.code),
            Mode::Kill => {
                self.mode = Mode::Menu;
                if key.code == KeyCode::Char('y')
                    && let Some(s) = self.selected()
                {
                    let result = flummux::kill(&s.id);
                    self.refresh();
                    self.status = result.err().or(self.status.take());
                }
                Outcome::Continue
            }
        }
    }

    fn on_menu_key(&mut self, code: KeyCode) -> Outcome {
        match code {
            KeyCode::Up | KeyCode::Char('k') => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => {
                self.cursor = (self.cursor + 1).min(self.last_row());
            }
            KeyCode::Home | KeyCode::Char('g') => self.cursor = 0,
            KeyCode::End | KeyCode::Char('G') => self.cursor = self.last_row(),
            KeyCode::Esc | KeyCode::Char('q') => return Outcome::Quit,
            KeyCode::Enter => match (self.cursor, self.selected()) {
                (_, Some(s)) => return Outcome::Launch(Action::Attach(s.id.clone())),
                (0, None) => return Outcome::Launch(Action::Ephemeral),
                (_, None) => {
                    self.mode = Mode::Name {
                        rename: false,
                        buf: String::new(),
                    };
                }
            },
            KeyCode::Char('r') => {
                if let Some(s) = self.selected() {
                    self.mode = Mode::Name {
                        rename: true,
                        buf: s.name.clone(),
                    };
                }
            }
            KeyCode::Char('d') if self.selected().is_some() => self.mode = Mode::Kill,
            KeyCode::Char(c) => {
                if let Some(i) = SHORTCUTS.iter().position(|&key| key == c)
                    && let Some(s) = self.stored.get(i)
                {
                    return Outcome::Launch(Action::Attach(s.id.clone()));
                }
            }
            _ => {}
        }
        Outcome::Continue
    }

    fn on_name_key(&mut self, code: KeyCode) -> Outcome {
        let Mode::Name { rename, buf } = &mut self.mode else {
            return Outcome::Continue;
        };
        match code {
            KeyCode::Esc => self.mode = Mode::Menu,
            KeyCode::Backspace => {
                buf.pop();
            }
            KeyCode::Char(c) => buf.push(c),
            KeyCode::Enter => {
                let (rename, name) = (*rename, buf.trim().to_string());
                if name.is_empty() {
                    if !rename {
                        return Outcome::Launch(Action::Stored(None));
                    }
                } else if let Err(e) = check_name(&name, &self.taken) {
                    self.status = Some(e);
                } else if rename {
                    self.rename_selected(&name);
                } else {
                    return Outcome::Launch(Action::Stored(Some(name)));
                }
            }
            _ => {}
        }
        Outcome::Continue
    }

    fn rename_selected(&mut self, name: &str) {
        let Some((id, old)) = self.selected().map(|s| (s.id.clone(), s.name.clone())) else {
            return;
        };
        if name != old
            && let Err(e) = flummux::rename(&id, name)
        {
            self.status = Some(e); // the box stays open to correct the name
            return;
        }
        self.mode = Mode::Menu;
        self.refresh();
        // The order may have changed: keep the cursor on the renamed session.
        if let Some(i) = self.stored.iter().position(|s| s.id == id) {
            self.cursor = NEW_ROWS + i;
        }
    }

    fn draw(&self) -> io::Result<()> {
        let mut out = io::stdout().lock();
        let (_, rows) = terminal::size()?;
        queue!(out, Clear(ClearType::All), MoveTo(0, 0))?;

        let marker = |row: usize| if row == self.cursor { ">" } else { " " };
        line(&mut out, " clarify")?;
        line(&mut out, "")?;
        line(&mut out, " New Session")?;
        line(&mut out, &format!(" {} Ephemeral", marker(0)))?;
        line(&mut out, &format!(" {} Stored", marker(1)))?;
        line(&mut out, "")?;
        line(&mut out, " Sessions")?;

        if self.stored.is_empty() {
            dim(&mut out, "     (none)")?;
        }
        let width = self.stored.iter().map(|s| s.name.chars().count()).max();
        let width = width.unwrap_or(0);
        // Scroll just enough to keep the selected session on screen.
        let visible = usize::from(rows).saturating_sub(OTHER_ROWS).max(1);
        let skip = (self.cursor + 1).saturating_sub(NEW_ROWS + visible);
        for (i, s) in self.stored.iter().enumerate().skip(skip).take(visible) {
            let (key, dash) = match SHORTCUTS.get(i) {
                Some(&key) => (key, '–'),
                None => (' ', ' '),
            };
            let plural = if s.windows == 1 { "" } else { "s" };
            let attached = if s.attached { "  (attached)" } else { "" };
            let (mark, name, windows) = (marker(NEW_ROWS + i), &s.name, s.windows);
            line(
                &mut out,
                &format!(" {mark} {key} {dash} {name:<width$}  {windows} window{plural}{attached}"),
            )?;
        }

        match &self.status {
            Some(status) => line(&mut out, &format!(" {status}"))?,
            None => line(&mut out, "")?,
        }
        match &self.mode {
            Mode::Menu => dim(
                &mut out,
                " [j/↓ k/↑] move  [↵] select  [1-9,0] attach  [r] rename  [d] kill  [^C] shell",
            )?,
            Mode::Name { rename, buf } => {
                let title = if *rename { " Rename " } else { " Name " };
                let count = buf.chars().count();
                // Show the end of a name that does not fit, with the cursor.
                let tail: String = buf
                    .chars()
                    .skip((count + 1).saturating_sub(BOX_WIDTH - 2))
                    .collect();
                let field = format!("{tail}_");
                let inner = BOX_WIDTH;
                line(&mut out, &format!(" ┌{title:─<inner$}┐"))?;
                line(&mut out, &format!(" │ {field:<w$} │", w = inner - 2))?;
                line(&mut out, &format!(" └{:─<inner$}┘", ""))?;
                let blank = if *rename { "" } else { "  blank = number it" };
                dim(&mut out, &format!(" [↵] confirm  [esc] cancel{blank}"))?;
            }
            Mode::Kill => {
                if let Some(s) = self.selected() {
                    let note = if s.attached { " It is attached." } else { "" };
                    line(&mut out, &format!(" Kill '{}'?{note} (y/n)", s.name))?;
                }
            }
        }
        out.flush()
    }
}

/// Why flummux, or its command line, would not take `name`. Failing here
/// keeps the picker open; hidden characters are left to flummux to refuse.
fn check_name(name: &str, taken: &[String]) -> Result<(), String> {
    if name.contains([':', '.']) {
        Err("a name cannot contain ':' or '.'".into())
    } else if name.starts_with('-') {
        Err("a name cannot start with '-'".into())
    } else if name.len() > 64 {
        Err("a name can be at most 64 bytes".into())
    } else if taken.iter().any(|t| t == name) {
        Err(format!("'{name}' is an ephemeral session"))
    } else {
        Ok(())
    }
}

fn line(out: &mut impl Write, text: &str) -> io::Result<()> {
    queue!(out, Print(text), Print("\r\n"))
}

fn dim(out: &mut impl Write, text: &str) -> io::Result<()> {
    queue!(out, SetAttribute(Attribute::Dim))?;
    line(out, text)?;
    queue!(out, SetAttribute(Attribute::Reset))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picker() -> Picker {
        let mut p = Picker::new(SortBy::Latest);
        p.stored = vec![Session {
            id: "$7".into(),
            name: "work".into(),
            windows: 1,
            attached: false,
            activity: 0,
            ephemeral: false,
        }];
        p.taken = vec!["0".into()];
        p
    }

    fn press(p: &mut Picker, code: KeyCode) -> Outcome {
        p.on_key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn type_name(p: &mut Picker, name: &str) -> Outcome {
        press(p, KeyCode::Char('j'));
        press(p, KeyCode::Enter);
        for c in name.chars() {
            press(p, KeyCode::Char(c));
        }
        press(p, KeyCode::Enter)
    }

    #[test]
    fn enter_on_each_row() {
        let mut p = picker();
        assert!(matches!(
            press(&mut p, KeyCode::Enter),
            Outcome::Launch(Action::Ephemeral)
        ));
        press(&mut p, KeyCode::Down);
        press(&mut p, KeyCode::Char('j'));
        press(&mut p, KeyCode::Char('j')); // stops at the last row
        assert!(matches!(
            press(&mut p, KeyCode::Enter),
            Outcome::Launch(Action::Attach(id)) if id == "$7"
        ));
    }

    #[test]
    fn digits_attach_by_stored_session_position() {
        let mut p = picker();
        for c in ['2', '0'] {
            assert!(matches!(press(&mut p, KeyCode::Char(c)), Outcome::Continue));
        }
        p.stored = (1..=11)
            .map(|i| Session {
                id: format!("${i}"),
                name: format!("work{i:02}"),
                windows: 1,
                attached: false,
                activity: 0,
                ephemeral: false,
            })
            .collect();
        press(&mut p, KeyCode::End);
        for (i, c) in "1234567890".chars().enumerate() {
            assert!(matches!(
                press(&mut p, KeyCode::Char(c)),
                Outcome::Launch(Action::Attach(id)) if id == format!("${}", i + 1)
            ));
        }
        assert!(matches!(
            press(&mut p, KeyCode::Enter),
            Outcome::Launch(Action::Attach(id)) if id == "$11"
        ));
    }

    #[test]
    fn names_a_stored_session_or_leaves_it_to_flummux() {
        // j and k are text in the name box, not movement
        assert!(matches!(
            type_name(&mut picker(), "jk10"),
            Outcome::Launch(Action::Stored(Some(n))) if n == "jk10"
        ));
        assert!(matches!(
            type_name(&mut picker(), ""),
            Outcome::Launch(Action::Stored(None))
        ));
    }

    #[test]
    fn refuses_bad_names_and_keeps_the_box_open() {
        for name in ["a:b", "a.b", "-x", "0"] {
            let mut p = picker();
            assert!(matches!(type_name(&mut p, name), Outcome::Continue));
            assert!(p.status.is_some() && matches!(p.mode, Mode::Name { .. }));
        }
    }

    #[test]
    fn ctrl_c_quits_from_the_name_box() {
        let mut p = picker();
        press(&mut p, KeyCode::Down);
        press(&mut p, KeyCode::Enter);
        let key = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert!(matches!(p.on_key(key), Outcome::Quit));
    }
}
