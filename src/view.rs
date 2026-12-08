use ratatui::{
    Frame,
    layout::{Constraint, Layout, Margin, Rect},
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, BorderType, Clear, List, ListItem, Paragraph, Wrap},
};
use tui_input::Input;

use crate::{
    picker::{Dialog, Picker},
    report::{Hit, Provider, clean, one_line},
    workspace::{Scope, Workspace},
};

const ACCENT: Color = Color::Rgb(106, 200, 187);
const MUTED: Color = Color::Indexed(246);
const LINE: Color = Color::Indexed(240);
const SELECTED: Color = Color::Rgb(40, 66, 75);

fn panel(title: String, active: bool) -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(if active { ACCENT } else { LINE }))
        .title(Span::styled(
            format!(" {title} "),
            Style::new().fg(if active { ACCENT } else { MUTED }),
        ))
}

fn badge(provider: Provider) -> Color {
    match provider {
        Provider::Claude => Color::Rgb(223, 158, 122),
        Provider::Codex => Color::Rgb(112, 203, 174),
        Provider::Antigravity | Provider::AntigravityApp => Color::Rgb(143, 180, 239),
        Provider::Opencode => Color::Rgb(200, 168, 228),
    }
}

pub fn draw(frame: &mut Frame, ui: &mut Picker, workspace: &Workspace) {
    let area = frame.area().inner(Margin {
        horizontal: 1,
        vertical: 0,
    });
    let status_height = if ui.status.is_empty() { 0 } else { 2 };
    let [header, scopes, input, question, body, status, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(3),
        Constraint::Length(u16::from(!ui.last_prompt.is_empty())),
        Constraint::Min(1),
        Constraint::Length(status_height),
        Constraint::Length(1),
    ])
    .areas(area);
    frame.render_widget(
        Line::from(vec![
            "convo-find".fg(ACCENT).bold(),
            Span::styled(
                format!("   {}", one_line(&workspace.cwd.to_string_lossy())),
                Style::new().fg(MUTED),
            ),
        ]),
        header,
    );
    let mut tabs = vec!["Scope   ".fg(MUTED)];
    for scope in Scope::ALL {
        let style = if scope == ui.scope {
            Style::new().bg(ACCENT).fg(Color::Black).bold()
        } else if workspace.allows(scope) {
            Style::new()
        } else {
            Style::new().fg(LINE)
        };
        tabs.push(Span::styled(format!(" {} ", scope.label()), style));
        tabs.push(" ".into());
    }
    frame.render_widget(Line::from(tabs), scopes);
    let prompt_label = if ui.last_prompt.is_empty() {
        "Prompt"
    } else {
        "Follow-up"
    };
    let hint = if ui.last_prompt.is_empty() {
        "Describe the conversation you remember…"
    } else {
        "Continue the search conversation…"
    };
    input_box(
        frame,
        input,
        &ui.prompt,
        prompt_label,
        hint,
        !ui.browsing && ui.dialog.is_none(),
    );
    if !ui.last_prompt.is_empty() {
        frame.render_widget(
            Line::from(vec!["You   ".fg(ACCENT), one_line(&ui.last_prompt).into()]),
            question,
        );
    }
    let [list, detail] = if area.width >= 78 {
        Layout::horizontal([Constraint::Percentage(41), Constraint::Percentage(59)]).areas(body)
    } else {
        Layout::vertical([Constraint::Percentage(40), Constraint::Percentage(60)]).areas(body)
    };
    let items = ui
        .hits
        .iter()
        .map(|h| {
            let updated = h.updated_at.split(['T', ' ']).next().unwrap_or("");
            ListItem::new(vec![
                Line::styled(one_line(&h.title), Style::new().bold()),
                Line::from(vec![
                    h.provider.label().fg(badge(h.provider)),
                    format!("   {}", one_line(updated)).fg(MUTED),
                ]),
            ])
        })
        .collect::<Vec<_>>();
    let list_block = panel(format!("Sessions · {}", ui.hits.len()), ui.browsing);
    if items.is_empty() {
        let text = if ui.busy {
            "Looking for matches…"
        } else if ui.last_prompt.is_empty() {
            "Your matches will appear here."
        } else {
            "No matches returned."
        };
        frame.render_widget(
            Paragraph::new(text)
                .fg(MUTED)
                .block(list_block)
                .wrap(Wrap { trim: false }),
            list,
        );
    } else {
        let results = List::new(items)
            .block(list_block)
            .highlight_symbol("▸ ")
            .highlight_style(Style::new().bg(SELECTED).fg(Color::White));
        frame.render_stateful_widget(results, list, &mut ui.list);
    }
    details(frame, detail, ui);
    let status_label = if ui.error {
        "Error   "
    } else if ui.busy {
        "Codex · working   "
    } else {
        "Codex   "
    };
    let color = if ui.error { Color::LightRed } else { ACCENT };
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            status_label.fg(color),
            one_line(&ui.status).into(),
        ]))
        .wrap(Wrap { trim: false }),
        status,
    );
    let enter = match (ui.browsing, ui.selected().map(|h| h.provider)) {
        (true, Some(Provider::AntigravityApp)) => "import into agy",
        (true, _) => "open",
        _ => "send",
    };
    let help = if area.width >= 78 {
        format!("Enter {enter}   ↑↓ select   Tab focus   F2 scope   PgUp/PgDn details   Esc quit")
    } else {
        format!("Enter {enter}  ↑↓ select  F2 scope  Tab focus  Esc quit")
    };
    frame.render_widget(Line::styled(help, Style::new().fg(MUTED)), footer);
    if let Some(dialog) = &ui.dialog {
        show_dialog(frame, dialog, workspace);
    }
}

fn input_box(frame: &mut Frame, area: Rect, input: &Input, label: &str, hint: &str, focus: bool) {
    let block = panel(label.to_owned(), focus);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.is_empty() {
        return;
    }
    let width = inner.width.saturating_sub(1) as usize;
    let scroll = input.visual_scroll(width);
    let content = if input.value().is_empty() {
        Span::styled(hint, Style::new().fg(MUTED))
    } else {
        Span::raw(input.value())
    };
    frame.render_widget(
        Paragraph::new(content).scroll((0, scroll.min(u16::MAX as usize) as u16)),
        inner,
    );
    if focus {
        let x = input.visual_cursor().saturating_sub(scroll).min(width) as u16;
        frame.set_cursor_position((inner.x + x, inner.y));
    }
}

fn details(frame: &mut Frame, area: Rect, ui: &mut Picker) {
    let block = panel("Session details".into(), false);
    let inner = block.inner(area).inner(Margin {
        horizontal: 1,
        vertical: 0,
    });
    frame.render_widget(block, area);
    let Some(hit) = ui.selected() else {
        return;
    };
    let mut lines = vec![
        Line::styled(
            one_line(&hit.title),
            Style::new().add_modifier(Modifier::BOLD),
        ),
        Line::styled(hit.provider.label(), Style::new().fg(badge(hit.provider))),
    ];
    for (heading, text) in [
        ("Why it matches", &hit.reason),
        ("Matching passage", &hit.evidence),
        ("Session summary", &hit.summary),
    ] {
        if !text.trim().is_empty() {
            lines.push(Line::default());
            lines.push(Line::styled(heading, Style::new().fg(ACCENT)));
            lines.extend(clean(text).lines().map(|line| Line::raw(line.to_owned())));
        }
    }
    lines.push(Line::default());
    for (label, value) in [
        ("Directory", &hit.cwd),
        ("Started", &hit.started_at),
        ("Updated", &hit.updated_at),
        ("ID", &hit.session_id),
    ] {
        if !value.is_empty() {
            lines.push(Line::from(vec![
                format!("{label}  ").fg(MUTED),
                one_line(value).into(),
            ]));
        }
    }
    let content = Paragraph::new(lines).wrap(Wrap { trim: false });
    let max = content
        .line_count(inner.width)
        .saturating_sub(inner.height as usize)
        .min(u16::MAX as usize) as u16;
    ui.detail_scroll = ui.detail_scroll.min(max);
    frame.render_widget(content.scroll((ui.detail_scroll, 0)), inner);
}

fn subject(hit: &Hit) -> Line<'static> {
    Line::from(vec![
        hit.provider.label().fg(badge(hit.provider)),
        format!("   {}", one_line(&hit.title)).bold(),
    ])
}

fn show_dialog(frame: &mut Frame, dialog: &Dialog, workspace: &Workspace) {
    let screen = frame.area();
    let width = screen.width.saturating_sub(2).min(76);
    let height = screen.height.saturating_sub(2).min(15);
    let area = Rect::new(
        screen.x + (screen.width - width) / 2,
        screen.y + (screen.height - height) / 2,
        width,
        height,
    );
    frame.render_widget(Clear, area);
    let title = match dialog {
        Dialog::Scope(_) => "Search scope",
        Dialog::Directory { .. } => "Choose a working directory",
    };
    let block = panel(title.into(), true);
    let inner = block.inner(area).inner(Margin {
        horizontal: 1,
        vertical: 0,
    });
    frame.render_widget(block, area);
    match dialog {
        Dialog::Scope(choice) => {
            let mut rows = Vec::new();
            for scope in Scope::ALL {
                let label = match scope {
                    Scope::All => "All projects",
                    Scope::Repo => "Clones and worktrees of this repository",
                    Scope::Worktree => "This checkout and its subdirectories",
                    Scope::Cwd => "This exact working directory",
                };
                let style = if scope == *choice {
                    Style::new().fg(ACCENT).bold()
                } else if workspace.allows(scope) {
                    Style::new()
                } else {
                    Style::new().fg(LINE)
                };
                let cursor = if scope == *choice { "▸" } else { " " };
                rows.push(Line::styled(
                    format!("{cursor} {:9} {label}", scope.label()),
                    style,
                ));
            }
            rows.push(Line::default());
            rows.push(Line::styled(
                "↑↓ select   Enter apply   Esc back",
                Style::new().fg(MUTED),
            ));
            frame.render_widget(Paragraph::new(rows).wrap(Wrap { trim: false }), inner);
        }
        Dialog::Directory {
            hit,
            choices,
            input,
            error,
        } => {
            let [info, field, help] = Layout::vertical([
                Constraint::Min(2),
                Constraint::Length(3),
                Constraint::Length(3),
            ])
            .areas(inner);
            let original = if hit.cwd.is_empty() {
                String::from("Working directory unknown")
            } else {
                format!("Missing directory   {}", one_line(&hit.cwd))
            };
            frame.render_widget(
                Paragraph::new(vec![subject(hit), Line::default(), original.into()])
                    .wrap(Wrap { trim: false }),
                info,
            );
            input_box(frame, field, input, "Resume in", "/path/to/checkout", true);
            let keys = if choices.is_empty() {
                "Type a directory   Enter open   Esc back".to_owned()
            } else {
                format!(
                    "↑↓ choose from {} checkouts or type a path   Enter open   Esc back",
                    choices.len()
                )
            };
            frame.render_widget(
                Paragraph::new(vec![
                    one_line(error).light_red().into(),
                    keys.fg(MUTED).into(),
                ])
                .wrap(Wrap { trim: false }),
                help,
            );
        }
    }
}
