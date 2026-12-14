mod queue;

use std::io::Write;
use std::sync::Mutex;

use chrono::SecondsFormat;
use serde_json::{Map, Value};
use shepherd_core::model::{Clock, SystemClock};
use tracing::field::{Field, Visit};
use tracing::level_filters::LevelFilter;
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

pub use queue::LogQueue;

/// Writes each event as one JSON line (plan/13); spans are not tracked.
pub struct JsonLogger<W> {
    max_level: Level,
    out: Mutex<W>,
}

impl<W: Write> JsonLogger<W> {
    pub fn new(out: W, max_level: Level) -> Self {
        Self {
            max_level,
            out: Mutex::new(out),
        }
    }
}

impl<W: Write + Send + 'static> Subscriber for JsonLogger<W> {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        *metadata.level() <= self.max_level
    }

    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(LevelFilter::from_level(self.max_level))
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut line = stamped(*event.metadata().level());
        event.record(&mut Fields(&mut line));
        let bytes = encode(line);
        let mut out = self
            .out
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // A full or closed log stream must never fail the request that logged.
        let _ = out.write_all(&bytes);
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

fn stamped(level: Level) -> Map<String, Value> {
    let mut line = Map::new();
    line.insert(
        "timestamp".into(),
        SystemClock
            .now()
            .to_rfc3339_opts(SecondsFormat::Millis, true)
            .into(),
    );
    line.insert("level".into(), level.as_str().into());
    line
}

// One write per line: stderr is unbuffered, and a formatted Value would
// reach it as one write(2) per JSON fragment.
fn encode(line: Map<String, Value>) -> Vec<u8> {
    let mut bytes = serde_json::to_vec(&Value::Object(line)).unwrap_or_default();
    bytes.push(b'\n');
    bytes
}

struct Fields<'a>(&'a mut Map<String, Value>);

impl Visit for Fields<'_> {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.0
            .insert(field.name().into(), format!("{value:?}").into());
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.0.insert(field.name().into(), value.into());
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.0.insert(field.name().into(), value.into());
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.0.insert(field.name().into(), value.into());
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.0.insert(field.name().into(), value.into());
    }
}
