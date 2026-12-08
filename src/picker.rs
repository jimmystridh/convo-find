use anyhow::{Context, Result};
use crossterm::{
    event::{
        DisableBracketedPaste, EnableBracketedPaste, Event, EventStream, KeyCode, KeyEvent,
        KeyEventKind, KeyModifiers,
    },
    execute,
};
use ratatui::widgets::ListState;
use std::{
    io,
    path::{Path, PathBuf},
};
use tokio_stream::StreamExt;
use tui_input::{Input, InputRequest, backend::crossterm::EventHandler};

use crate::{
    agent::{Agent, Request, Update},
    launch::{Selection, existing_dir, validate_id},
    report::{Hit, one_line},
    view,
    workspace::{Scope, Workspace},
};

#[derive(Default)]
pub struct Picker {
    pub scope: Scope,
    pub prompt: Input,
    pub last_prompt: String,
    pub hits: Vec<Hit>,
    pub list: ListState,
    pub browsing: bool,
    pub detail_scroll: u16,
    pub status: String,
    pub error: bool,
    pub busy: bool,
    pub dialog: Option<Dialog>,
    revision: u64,
}

pub enum Dialog {
    Scope(Scope),
    Directory {
        hit: Box<Hit>,
        choices: Vec<PathBuf>,
        input: Input,
        error: String,
    },
}

enum Action {
    Stay,
    Quit,
    Open(Box<Selection>),
}

impl Picker {
    pub fn selected(&self) -> Option<&Hit> {
        self.list.selected().and_then(|i| self.hits.get(i))
    }

    fn submit(&mut self, agent: &Agent, workspace: &Workspace, prompt: &str) -> Result<()> {
        self.revision += 1;
        agent
            .requests
            .send(Request {
                revision: self.revision,
                prompt: workspace.prompt(self.scope, prompt),
            })
            .map_err(|_| anyhow::anyhow!("The Codex search worker stopped"))?;
        self.status = if self.busy {
            "Follow-up queued in the same conversation…"
        } else {
            "Contacting Codex…"
        }
        .into();
        self.busy = true;
        self.error = false;
        self.browsing = true;
        Ok(())
    }

    fn update(&mut self, revision: u64, update: Update) {
        if revision != self.revision {
            return;
        }
        match update {
            Update::Activity(text) => self.status = one_line(&text),
            Update::Hit(hit) => {
                if let Some(i) = self.hits.iter().position(|h| h.same_session(&hit)) {
                    self.hits[i] = hit;
                } else {
                    self.hits.push(hit);
                }
                if self.list.selected().is_none() {
                    self.list.select(Some(0));
                }
            }
            Update::Report(report) => {
                let keep = self
                    .selected()
                    .and_then(|old| report.matches.iter().position(|h| h.same_session(old)));
                if keep.is_none() {
                    self.detail_scroll = 0;
                }
                self.hits = report.matches;
                self.list
                    .select(keep.or_else(|| (!self.hits.is_empty()).then_some(0)));
                self.status = one_line(&report.message);
            }
            Update::Finished(result) => {
                self.busy = false;
                if let Err(e) = result {
                    self.error = true;
                    self.status = format!("{e:#}");
                }
                if self.hits.is_empty() {
                    self.browsing = false;
                }
            }
        }
    }

    fn move_by(&mut self, offset: isize) {
        if self.hits.is_empty() {
            return;
        }
        let current = self.list.selected().unwrap_or(0);
        let index = if self.browsing {
            current
                .saturating_add_signed(offset)
                .min(self.hits.len() - 1)
        } else {
            current
        };
        self.list.select(Some(index));
        self.browsing = true;
        self.detail_scroll = 0;
    }

    fn open(&mut self) -> Option<Selection> {
        let hit = self.selected()?.clone();
        if let Err(e) = validate_id(&hit.session_id) {
            self.status = e.to_string();
            self.error = true;
            return None;
        }
        let original = PathBuf::from(&hit.cwd);
        if existing_dir(&original) {
            return Some(Selection {
                hit,
                directory: original,
            });
        }
        let mut choices = Vec::new();
        for dir in &hit.alternate_dirs {
            if existing_dir(dir) && !choices.contains(dir) {
                choices.push(dir.clone());
            }
        }
        let input = Input::new(
            choices
                .first()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
        );
        self.dialog = Some(Dialog::Directory {
            hit: Box::new(hit),
            choices,
            input,
            error: String::new(),
        });
        None
    }

    fn dialog_key(
        &mut self,
        key: KeyEvent,
        workspace: &Workspace,
        agent: &Agent,
    ) -> Result<Action> {
        if key.code == KeyCode::Esc {
            self.dialog = None;
            return Ok(Action::Stay);
        }
        match self.dialog.as_mut().expect("a dialog is open") {
            Dialog::Scope(choice) => match key.code {
                KeyCode::Up | KeyCode::Left => *choice = workspace.step_scope(*choice, true),
                KeyCode::Down | KeyCode::Right | KeyCode::Tab | KeyCode::F(2) => {
                    *choice = workspace.step_scope(*choice, false)
                }
                KeyCode::Enter => {
                    let scope = *choice;
                    self.dialog = None;
                    self.change_scope(scope, workspace, agent)?;
                }
                _ => {}
            },
            Dialog::Directory {
                hit,
                choices,
                input,
                error,
            } => match key.code {
                KeyCode::Enter => {
                    let value = input.value();
                    let directory = if let Some(relative) = value.strip_prefix("~/") {
                        dirs::home_dir().unwrap_or_default().join(relative)
                    } else {
                        PathBuf::from(value)
                    };
                    if !existing_dir(&directory) {
                        *error = "Choose an existing directory using its absolute path.".into();
                    } else {
                        let selection = Selection {
                            hit: hit.as_ref().clone(),
                            directory,
                        };
                        self.dialog = None;
                        return Ok(Action::Open(Box::new(selection)));
                    }
                }
                KeyCode::Up | KeyCode::Down if !choices.is_empty() => {
                    let current = choices.iter().position(|p| p == Path::new(input.value()));
                    let length = choices.len();
                    let index = match (current, key.code) {
                        (Some(i), KeyCode::Up) => (i + length - 1) % length,
                        (Some(i), _) => (i + 1) % length,
                        _ => 0,
                    };
                    *input = Input::new(choices[index].to_string_lossy().into_owned());
                    error.clear();
                }
                _ => {
                    input.handle_event(&Event::Key(key));
                    error.clear();
                }
            },
        }
        Ok(Action::Stay)
    }

    fn paste(&mut self, text: &str) {
        let input = match &mut self.dialog {
            Some(Dialog::Directory { input, .. }) => input,
            Some(Dialog::Scope(_)) => return,
            None => {
                self.browsing = false;
                &mut self.prompt
            }
        };
        for ch in text.chars() {
            if ch == '\n' || ch == '\t' {
                input.handle(InputRequest::InsertChar(' '));
            } else if !ch.is_control() {
                input.handle(InputRequest::InsertChar(ch));
            }
        }
    }

    fn change_scope(&mut self, scope: Scope, workspace: &Workspace, agent: &Agent) -> Result<()> {
        if self.scope == scope {
            return Ok(());
        }
        self.scope = scope;
        self.hits.clear();
        self.list.select(None);
        self.detail_scroll = 0;
        if !self.last_prompt.is_empty() {
            self.submit(
                agent,
                workspace,
                "Revisit our current search in the newly selected scope.",
            )?;
        }
        Ok(())
    }

    fn key(&mut self, key: KeyEvent, workspace: &Workspace, agent: &Agent) -> Result<Action> {
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return Ok(Action::Quit);
        }
        if self.dialog.is_some() {
            return self.dialog_key(key, workspace, agent);
        }
        match key.code {
            KeyCode::Esc => return Ok(Action::Quit),
            KeyCode::F(2) => self.dialog = Some(Dialog::Scope(self.scope)),
            KeyCode::Tab | KeyCode::BackTab => {
                self.browsing = !self.browsing && !self.hits.is_empty()
            }
            KeyCode::Down => self.move_by(1),
            KeyCode::Up => self.move_by(-1),
            KeyCode::PageUp => self.detail_scroll = self.detail_scroll.saturating_sub(5),
            KeyCode::PageDown => self.detail_scroll = self.detail_scroll.saturating_add(5),
            KeyCode::Enter if self.browsing => {
                if let Some(s) = self.open() {
                    return Ok(Action::Open(Box::new(s)));
                }
            }
            KeyCode::Enter if !self.prompt.value().trim().is_empty() => {
                let prompt = self.prompt.value().to_owned();
                self.submit(agent, workspace, &prompt)?;
                self.last_prompt = prompt;
                self.prompt.reset();
            }
            _ => {
                if self.prompt.handle_event(&Event::Key(key)).is_some() {
                    self.browsing = false;
                }
            }
        }
        Ok(Action::Stay)
    }
}

pub async fn choose(
    workspace: &Workspace,
    agent: &mut Agent,
    initial: String,
) -> Result<Option<Selection>> {
    let mut terminal = ratatui::try_init().inspect_err(|_| ratatui::restore())?;
    let result = async {
        execute!(io::stdout(), EnableBracketedPaste)?;
        let mut ui = Picker::default();
        if !initial.trim().is_empty() {
            ui.submit(agent, workspace, &initial)?;
            ui.last_prompt = initial;
        }
        let mut keys = EventStream::new();
        loop {
            terminal.draw(|frame| view::draw(frame, &mut ui, workspace))?;
            tokio::select! {
                update = agent.updates.recv() => {
                    let (revision, event) = update.context("The Codex search worker stopped")?;
                    ui.update(revision, event);
                }
                input = keys.next() => match input.transpose()? {
                    None => return Ok(None),
                    Some(Event::Paste(text)) => ui.paste(&text),
                    Some(Event::Key(key)) if key.kind != KeyEventKind::Release => {
                        match ui.key(key, workspace, agent)? {
                            Action::Stay => {}
                            Action::Quit => return Ok(None),
                            Action::Open(selection) => return Ok(Some(*selection)),
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    .await;
    let _ = execute!(io::stdout(), DisableBracketedPaste);
    let _ = terminal.show_cursor();
    ratatui::try_restore()?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::{Provider, Report};

    fn hit(id: &str) -> Hit {
        Hit {
            provider: Provider::Claude,
            session_id: id.into(),
            title: id.into(),
            cwd: String::new(),
            started_at: String::new(),
            updated_at: String::new(),
            summary: String::new(),
            reason: String::new(),
            evidence: String::new(),
            alternate_dirs: Vec::new(),
        }
    }

    #[test]
    fn agent_owns_order_and_membership_while_selection_tracks_identity() {
        let mut ui = Picker {
            revision: 2,
            ..Default::default()
        };
        ui.update(2, Update::Hit(hit("a")));
        ui.update(2, Update::Hit(hit("b")));
        ui.update(2, Update::Hit(hit("b")));
        ui.list.select(Some(1));
        ui.update(
            2,
            Update::Report(Report {
                matches: vec![hit("b"), hit("c")],
                message: "Refined".into(),
            }),
        );
        ui.update(1, Update::Hit(hit("stale")));
        assert_eq!(
            ui.hits
                .iter()
                .map(|h| h.session_id.as_str())
                .collect::<Vec<_>>(),
            ["b", "c"]
        );
        assert_eq!(ui.list.selected(), Some(0));
        ui.update(
            2,
            Update::Report(Report {
                matches: Vec::new(),
                message: "No matches".into(),
            }),
        );
        assert!(ui.selected().is_none());
    }

    #[tokio::test]
    async fn missing_worktree_can_be_replaced_without_losing_the_selected_session() {
        let root = tempfile::tempdir().unwrap();
        let replacement = root.path().join("another checkout");
        std::fs::create_dir(&replacement).unwrap();
        let missing = root.path().join("removed");
        let mut session = hit("chosen");
        session.cwd = missing.to_string_lossy().into();
        session.alternate_dirs = vec![missing, replacement.clone(), replacement.clone()];
        let mut ui = Picker::default();
        ui.update(0, Update::Hit(session));
        assert!(ui.open().is_none());
        let Some(Dialog::Directory { choices, .. }) = &ui.dialog else {
            panic!("expected checkout selector")
        };
        assert_eq!(choices, std::slice::from_ref(&replacement));
        let agent = Agent::new("unused".into(), String::new());
        let workspace = Workspace::discover().unwrap();
        let action = ui
            .dialog_key(KeyCode::Enter.into(), &workspace, &agent)
            .unwrap();
        let Action::Open(selection) = action else {
            panic!("expected a selected checkout")
        };
        assert_eq!(selection.directory, replacement);
        assert_eq!(selection.hit.session_id, "chosen");
        agent.close().await;
    }
}
