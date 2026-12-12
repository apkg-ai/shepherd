use std::collections::HashSet;
use std::fmt;
use std::rc::Rc;

use serde::de::{self, DeserializeSeed, Deserializer as _, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use serde_json::error::Category;
use shepherd_core::error::DomainError;
use shepherd_core::model::StreamingRequestHash;
use shepherd_core::portability::{ImportRecord, Section};
use tokio::sync::mpsc;

use super::schemas::RecordSchemas;
use super::upload::{Chunk, Meter, Stop, UploadReader};
use crate::convert::portability::import_record;

const SCALARS: [&str; 3] = ["version", "exported_at", "project"];
const NOT_AN_OBJECT: &str = "must be an export document object";

/// One validated piece of the document, in body order; `Done` carries the
/// replay hash.
pub(super) enum Item {
    Version(String),
    Section(Section),
    Record(usize, Box<ImportRecord>),
    Done(String),
}

pub(super) enum Failure {
    Malformed(String),
    Rejected(DomainError),
    Stopped(Stop),
    Internal,
}

pub(super) type Parsed = Result<Item, Failure>;

/// Parses an ExportDocument from `chunks` on the calling blocking thread,
/// sending each item as soon as it validates and a final `Done` or failure.
pub(super) fn run(
    chunks: mpsc::Receiver<Chunk>,
    items: mpsc::Sender<Parsed>,
    method: &str,
    path: &str,
) {
    let meter = Rc::new(Meter::default());
    let mut parser = Parser {
        meter: meter.clone(),
        items,
        hash: StreamingRequestHash::new(method, path),
        failure: None,
        expected: (String::new(), NOT_AN_OBJECT),
    };
    let mut deserializer =
        serde_json::Deserializer::from_reader(UploadReader::new(chunks, meter.clone()));
    let parsed = (&mut deserializer)
        .deserialize_map(Document(&mut parser))
        .and_then(|()| deserializer.end());
    let last = match parsed {
        Ok(()) => Ok(Item::Done(parser.hash.finish())),
        Err(err) => Err(parser
            .failure
            .take()
            .or_else(|| meter.stop().map(Failure::Stopped))
            .unwrap_or_else(|| match err.classify() {
                // Only a wrong top-level or member type reaches here as data.
                Category::Data => {
                    let (pointer, message) = parser.expected;
                    Failure::Rejected(invalid(pointer, message))
                }
                _ => Failure::Malformed(err.to_string()),
            })),
    };
    let _ = parser.items.blocking_send(last);
}

fn invalid(pointer: String, message: &str) -> DomainError {
    DomainError::InvalidImport {
        pointer,
        message: message.to_string(),
    }
}

struct Parser {
    meter: Rc<Meter>,
    items: mpsc::Sender<Parsed>,
    hash: StreamingRequestHash,
    failure: Option<Failure>,
    // Where a type mismatch would be, and what belongs there.
    expected: (String, &'static str),
}

impl Parser {
    fn fail<E: de::Error>(&mut self, failure: Failure) -> E {
        self.failure = Some(failure);
        E::custom("import stopped")
    }

    fn reject<E: de::Error>(&mut self, pointer: String, message: &str) -> E {
        self.fail(Failure::Rejected(invalid(pointer, message)))
    }

    fn send<E: de::Error>(&mut self, item: Item) -> Result<(), E> {
        match self.items.blocking_send(Ok(item)) {
            Ok(()) => Ok(()),
            Err(_) => Err(self.fail(Failure::Stopped(Stop::Broken))),
        }
    }

    fn check<E: de::Error>(&mut self, member: &str, value: &Value, pointer: &str) -> Result<(), E> {
        RecordSchemas::get()
            .check(member, value, pointer)
            .map_err(|err| self.fail(Failure::Rejected(err)))
    }

    fn record<E: de::Error>(
        &mut self,
        section: Option<Section>,
        member: &str,
        value: Value,
        pointer: &str,
    ) -> Result<ImportRecord, E> {
        self.check(member, &value, pointer)?;
        import_record(section, value, pointer).map_err(|err| self.fail(Failure::Rejected(err)))
    }
}

struct Document<'p>(&'p mut Parser);

impl<'de> Visitor<'de> for Document<'_> {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("an export document object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let parser = self.0;
        let mut seen = HashSet::new();
        while let Some(member) = map.next_key::<String>()? {
            let section = Section::from_name(&member);
            if section.is_none() && !SCALARS.contains(&member.as_str()) {
                return Err(parser.reject(String::new(), "contains unsupported properties"));
            }
            let pointer = format!("/{member}");
            if !seen.insert(member.clone()) {
                return Err(parser.reject(pointer, "appears more than once"));
            }
            parser.meter.next_record();
            if let Some(section) = section {
                parser.hash.array(&member);
                parser.send(Item::Section(section))?;
                parser.expected = (pointer, "must be an array");
                map.next_value_seed(Records {
                    parser: &mut *parser,
                    section,
                })?;
                parser.expected = (String::new(), NOT_AN_OBJECT);
                continue;
            }
            let value: Value = map.next_value()?;
            parser.hash.value(&member, &value);
            match (member.as_str(), value.as_str()) {
                // The core decides which versions import.
                ("version", Some(version)) => parser.send(Item::Version(version.to_string()))?,
                ("project", _) => {
                    let record = parser.record(None, &member, value, &pointer)?;
                    parser.send(Item::Record(0, Box::new(record)))?;
                }
                _ => parser.check(&member, &value, &pointer)?,
            }
        }
        if !seen.contains("exported_at") {
            return Err(parser.reject("/exported_at".to_string(), "is required"));
        }
        Ok(())
    }
}

struct Records<'p> {
    parser: &'p mut Parser,
    section: Section,
}

impl<'de> DeserializeSeed<'de> for Records<'_> {
    type Value = ();

    fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for Records<'_> {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("an array of records")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        let name = self.section.name();
        let mut index = 0;
        while let Some(value) = seq.next_element::<Value>()? {
            let pointer = format!("/{name}/{index}");
            self.parser.hash.element(name, &value);
            let record = self
                .parser
                .record(Some(self.section), name, value, &pointer)?;
            self.parser.send(Item::Record(index, Box::new(record)))?;
            self.parser.meter.next_record();
            index += 1;
        }
        Ok(())
    }
}
