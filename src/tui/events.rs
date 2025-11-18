//! Event handling for the TUI

use anyhow::Result;
use crossterm::event::{self, Event as CrosstermEvent, KeyCode, KeyEvent, KeyModifiers};
use std::time::Duration;
use tokio::sync::mpsc;

/// Application event
#[derive(Debug, Clone)]
pub enum Event {
    /// Key press event
    Key(KeyEvent),
    /// Terminal resize
    Resize(u16, u16),
    /// Tick for animations/updates
    Tick,
    /// Quit the application
    Quit,
}

/// Async event handler that doesn't block the tokio runtime
pub struct EventHandler {
    rx: mpsc::UnboundedReceiver<Event>,
    _task: tokio::task::JoinHandle<()>,
}

impl EventHandler {
    /// Create a new async event handler
    pub fn new(tick_rate: Duration) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        
        // Spawn a task to poll for crossterm events without blocking the runtime
        let task = tokio::spawn(async move {
            let mut ticker = tokio::time::interval(tick_rate);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            
            loop {
                tokio::select! {
                    _ = ticker.tick() => {
                        if tx.send(Event::Tick).is_err() {
                            break; // Receiver dropped, exit
                        }
                    }
                    
                    // Poll for events in a blocking thread pool to avoid blocking the runtime
                    result = tokio::task::spawn_blocking(|| -> Result<Option<Event>> {
                        // Check if an event is available (with very short timeout for responsiveness)
                        if event::poll(Duration::from_millis(10))? {
                            match event::read()? {
                                CrosstermEvent::Key(key) => {
                                    // Handle Ctrl+C and Ctrl+Q for quit
                                    if (key.code == KeyCode::Char('c') || key.code == KeyCode::Char('q')) 
                                        && key.modifiers.contains(KeyModifiers::CONTROL) {
                                        Ok(Some(Event::Quit))
                                    } else {
                                        // Let main loop handle all other keys (including Esc)
                                        Ok(Some(Event::Key(key)))
                                    }
                                }
                                CrosstermEvent::Resize(w, h) => Ok(Some(Event::Resize(w, h))),
                                _ => Ok(None),
                            }
                        } else {
                            Ok(None)
                        }
                    }) => {
                        if let Ok(Ok(Some(event))) = result {
                            if tx.send(event).is_err() {
                                break; // Receiver dropped, exit
                            }
                        }
                    }
                }
            }
        });
        
        EventHandler { rx, _task: task }
    }
    
    /// Wait for the next event (async)
    pub async fn next(&mut self) -> Result<Event> {
        self.rx.recv()
            .await
            .ok_or_else(|| anyhow::anyhow!("Event channel closed"))
    }
}

impl Default for EventHandler {
    fn default() -> Self {
        // Faster polling for responsive input (100ms ticks)
        Self::new(Duration::from_millis(100))
    }
}
