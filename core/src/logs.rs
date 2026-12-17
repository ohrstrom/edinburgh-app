//! Keeps the latest log messages for display, in addition to the output on the terminal.

use std::collections::VecDeque;
use std::fmt::{Debug, Write};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use chrono::{DateTime, Local};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer};

/// Per group: debug messages must not push out warnings.
const MAX_ENTRIES: usize = 2000;

#[derive(Debug)]
pub struct Entry {
    number: u64,
    pub time: DateTime<Local>,
    pub level: Level,
    /// Module the message is from.
    pub target: String,
    pub message: String,
}

impl Entry {
    pub fn time(&self) -> String {
        self.time.format("%H:%M:%S%.3f").to_string()
    }
}

#[derive(Default)]
struct Entries {
    next: u64,
    /// Error, warning, info
    main: VecDeque<Arc<Entry>>,
    debug: VecDeque<Arc<Entry>>,
}

#[derive(Clone, Default)]
pub struct Logs(Arc<Mutex<Entries>>);

static LOGS: LazyLock<Logs> = LazyLock::new(Logs::default);

/// The messages of this process.
pub fn logs() -> &'static Logs {
    &LOGS
}

impl Logs {
    fn lock(&self) -> MutexGuard<'_, Entries> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Messages up to a level (`Level::INFO` includes warnings and errors), oldest first.
    /// The list is a copy: whoever shows it may log itself.
    pub fn entries(&self, level: Level) -> Vec<Arc<Entry>> {
        let entries = self.lock();
        let mut list: Vec<_> = entries
            .main
            .iter()
            .chain(&entries.debug)
            .filter(|e| e.level <= level)
            .cloned()
            .collect();
        drop(entries);
        list.sort_by_key(|e| e.number);
        list
    }

    pub fn clear(&self) {
        let mut entries = self.lock();
        entries.main.clear();
        entries.debug.clear();
    }
}

/// Collects the message and, for records of the `log` crate, their origin.
#[derive(Default)]
struct Visitor {
    message: String,
    fields: String,
    target: Option<String>,
}

impl Visit for Visitor {
    fn record_str(&mut self, field: &Field, value: &str) {
        match field.name() {
            "log.target" => self.target = Some(value.to_owned()),
            "message" => self.message = value.to_owned(),
            _ => self.record_debug(field, &value),
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        let _ = match field.name() {
            "message" => write!(self.message, "{value:?}"),
            name if name.starts_with("log.") => Ok(()),
            name => write!(self.fields, " {name}={value:?}"),
        };
    }
}

impl<S: Subscriber> Layer<S> for Logs {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let mut visitor = Visitor::default();
        event.record(&mut visitor);
        let metadata = event.metadata();
        let level = *metadata.level();

        let mut entries = self.lock();
        let number = entries.next;
        entries.next += 1;
        let entry = Arc::new(Entry {
            number,
            time: Local::now(),
            level,
            target: visitor
                .target
                .unwrap_or_else(|| metadata.target().to_owned()),
            message: visitor.message + &visitor.fields,
        });
        let group = if level <= Level::INFO {
            &mut entries.main
        } else {
            &mut entries.debug
        };
        if group.len() == MAX_ENTRIES {
            group.pop_front();
        }
        group.push_back(entry);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracing_subscriber::prelude::*;

    #[test]
    fn keeps_warnings_while_debug_messages_are_dropped() {
        let logs = Logs::default();
        let subscriber = tracing_subscriber::registry().with(logs.clone());
        tracing::subscriber::with_default(subscriber, || {
            tracing::warn!(port = 8855, "connection lost");
            for n in 0..MAX_ENTRIES + 10 {
                tracing::debug!("number {n}");
            }
            tracing::info!("connected");
        });

        let list = logs.entries(Level::INFO);
        let messages: Vec<_> = list.iter().map(|e| e.message.as_str()).collect();
        assert_eq!(messages, ["connection lost port=8855", "connected"]);
        assert_eq!(list[0].target, module_path!());

        let list = logs.entries(Level::DEBUG);
        assert_eq!(list.len(), MAX_ENTRIES + 2);
        assert_eq!(list[1].message, "number 10");
        assert_eq!(list.last().unwrap().message, "connected");

        logs.clear();
        assert!(logs.entries(Level::DEBUG).is_empty());
    }
}
