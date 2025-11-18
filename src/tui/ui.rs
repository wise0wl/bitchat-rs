//! UI rendering for the TUI

use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, Paragraph, Wrap},
    Frame,
};

use super::app::App;

/// Render the UI
pub fn render(f: &mut Frame, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(3),      // Main area
            Constraint::Length(3),   // Input box
            Constraint::Length(1),   // Status bar
        ])
        .split(f.area());
    
    let main_chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(20),  // Sidebar
            Constraint::Min(40),     // Messages
        ])
        .split(chunks[0]);
    
    render_sidebar(f, app, main_chunks[0]);
    render_messages(f, app, main_chunks[1]);
    render_input(f, app, chunks[1]);
    render_status_bar(f, app, chunks[2]);
    
    if app.show_help {
        render_help_overlay(f, f.area());
    }
}

/// Render the sidebar with channels and users
fn render_sidebar(f: &mut Frame, app: &App, area: Rect) {
    let sidebar_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage(60),  // Channels
            Constraint::Percentage(40),  // Users
        ])
        .split(area);
    
    // Channels
    let channels: Vec<ListItem> = app
        .channels
        .iter()
        .enumerate()
        .map(|(i, channel)| {
            let style = if i == app.sidebar_index {
                Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)
            } else if channel == &app.current_channel {
                Style::default().fg(Color::Green)
            } else {
                Style::default()
            };
            
            let prefix = if channel.starts_with('#') {
                "📢 "
            } else {
                "💬 "
            };
            
            ListItem::new(format!("{}{}", prefix, channel)).style(style)
        })
        .collect();
    
    let channels_block = Block::default()
        .borders(Borders::ALL)
        .title("Channels")
        .border_style(Style::default().fg(Color::Cyan));
    
    let channels_list = List::new(channels).block(channels_block);
    f.render_widget(channels_list, sidebar_chunks[0]);
    
    // Online users
    let online_users_sorted = app.get_online_users_sorted();
    let users: Vec<ListItem> = online_users_sorted
        .iter()
        .map(|user| {
            let style = if user == &app.nickname {
                Style::default().fg(Color::Yellow)
            } else {
                Style::default().fg(Color::White)
            };
            ListItem::new(format!("👤 {}", user)).style(style)
        })
        .collect();
    
    let users_block = Block::default()
        .borders(Borders::ALL)
        .title(format!("Online ({})", online_users_sorted.len()))
        .border_style(Style::default().fg(Color::Cyan));
    
    let users_list = List::new(users).block(users_block);
    f.render_widget(users_list, sidebar_chunks[1]);
}

/// Render the message area
fn render_messages(f: &mut Frame, app: &App, area: Rect) {
    let messages = app.current_messages();
    
    let mut text = Vec::new();
    for msg in messages.iter() {
        let time = msg.timestamp.format("%H:%M:%S");
        
        let line = if msg.is_system {
            Line::from(vec![
                Span::styled(
                    format!("[{}] ", time),
                    Style::default().fg(Color::DarkGray),
                ),
                Span::styled(
                    format!("*** {}", msg.content),
                    Style::default().fg(Color::Yellow).add_modifier(Modifier::ITALIC),
                ),
            ])
        } else if msg.is_direct {
            Line::from(vec![
                Span::styled(
                    format!("[{}] ", time),
                    Style::default().fg(Color::DarkGray),
                ),
                Span::styled(
                    format!("[DM] "),
                    Style::default().fg(Color::Magenta).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("<{}> ", msg.sender),
                    Style::default().fg(Color::Cyan),
                ),
                Span::styled(
                    &msg.content,
                    Style::default().fg(Color::White),
                ),
            ])
        } else {
            let sender_color = if msg.sender == app.nickname {
                Color::Yellow
            } else {
                Color::Cyan
            };
            
            Line::from(vec![
                Span::styled(
                    format!("[{}] ", time),
                    Style::default().fg(Color::DarkGray),
                ),
                Span::styled(
                    format!("<{}> ", msg.sender),
                    Style::default().fg(sender_color),
                ),
                Span::styled(
                    &msg.content,
                    Style::default().fg(Color::White),
                ),
            ])
        };
        
        text.push(line);
    }
    
    let title = format!(" {} ", app.current_channel);
    let messages_block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .border_style(Style::default().fg(Color::Cyan));
    
    let paragraph = Paragraph::new(text)
        .block(messages_block)
        .wrap(Wrap { trim: true });
    
    f.render_widget(paragraph, area);
}

/// Render the input box
fn render_input(f: &mut Frame, app: &App, area: Rect) {
    let input = Paragraph::new(app.input.as_str())
        .style(Style::default().fg(Color::White))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!(" {} ", app.nickname))
                .border_style(Style::default().fg(Color::Green)),
        );
    f.render_widget(input, area);
    
    // Show cursor
    f.set_cursor_position((
        area.x + app.cursor_position as u16 + 1,
        area.y + 1,
    ));
}

/// Render the status bar
fn render_status_bar(f: &mut Frame, app: &App, area: Rect) {
    let status_text = if let Some(ref status) = app.status {
        status.clone()
    } else {
        let connection = if app.connected {
            "🟢 Connected"
        } else {
            "🔴 Disconnected"
        };
        format!("{} | Press Ctrl+C to quit | F1 for help", connection)
    };
    
    let status = Paragraph::new(status_text)
        .style(Style::default().bg(Color::DarkGray).fg(Color::White))
        .alignment(Alignment::Left);
    
    f.render_widget(status, area);
}

/// Render help overlay
fn render_help_overlay(f: &mut Frame, area: Rect) {
    use super::commands::Command;
    
    let help_text: Vec<Line> = Command::help_text()
        .into_iter()
        .map(|s| Line::from(s))
        .collect();
    
    // Center the help box
    let width = area.width.min(60);
    let height = area.height.min(20);
    let x = (area.width.saturating_sub(width)) / 2;
    let y = (area.height.saturating_sub(height)) / 2;
    
    let help_area = Rect {
        x: area.x + x,
        y: area.y + y,
        width,
        height,
    };
    
    let help_block = Block::default()
        .borders(Borders::ALL)
        .title(" Help (Press ESC to close) ")
        .border_style(Style::default().fg(Color::Yellow))
        .style(Style::default().bg(Color::Black));
    
    let help_paragraph = Paragraph::new(help_text)
        .block(help_block)
        .wrap(Wrap { trim: true });
    
    f.render_widget(help_paragraph, help_area);
}
