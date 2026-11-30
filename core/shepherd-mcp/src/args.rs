use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use shepherd_client::{CallOptions, PageQuery, strict};

use crate::catalog::ToolDef;
use crate::result::Failure;

/// A tool call's arguments; a name outside the tool's schema refuses the call before anything is sent.
pub struct Args<'a> {
    values: Map<String, Value>,
    def: &'a ToolDef,
}

impl<'a> Args<'a> {
    pub fn new(def: &'a ToolDef, arguments: Option<Map<String, Value>>) -> Result<Self, Failure> {
        let values = arguments.unwrap_or_default();
        let unknown: Vec<String> = values
            .keys()
            .filter(|name| !def.accepts(name))
            .map(|name| format!("`{name}`"))
            .collect();
        if !unknown.is_empty() {
            return Err(Failure::Refused(format!(
                "not arguments of {}: {}",
                def.tool.name,
                unknown.join(", ")
            )));
        }
        Ok(Self { values, def })
    }

    pub fn get<T: DeserializeOwned>(&self, name: &str) -> Result<T, Failure> {
        self.opt(name)?
            .ok_or_else(|| Failure::Refused(format!("`{name}` is required")))
    }

    /// An optional argument; `null` counts as absent.
    pub fn opt<T: DeserializeOwned>(&self, name: &str) -> Result<Option<T>, Failure> {
        debug_assert!(
            self.def.accepts(name),
            "{} reads `{name}`, which its schema lacks",
            self.def.tool.name
        );
        match self.values.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => strict::from_value(value.clone())
                .map(Some)
                .map_err(|detail| Failure::Refused(format!("`{name}`: {detail}"))),
        }
    }

    /// The request body, regrouped from its flattened fields and decoded strictly.
    pub fn body<T: DeserializeOwned>(&self) -> Result<T, Failure> {
        let body: Map<String, Value> = self
            .def
            .body
            .iter()
            .filter_map(|name| Some((name.clone(), self.values.get(name)?.clone())))
            .collect();
        strict::from_value(Value::Object(body)).map_err(Failure::Refused)
    }

    pub fn page(&self) -> Result<PageQuery, Failure> {
        Ok(PageQuery {
            cursor: self.opt("cursor")?,
            limit: self.opt("limit")?,
        })
    }

    pub fn keyed(&self) -> Result<CallOptions, Failure> {
        Ok(CallOptions::new().idempotency_key(self.get("idempotency_key")?))
    }

    pub fn guarded(&self) -> Result<CallOptions, Failure> {
        Ok(self.keyed()?.if_match(self.get("expected_revision")?))
    }
}

#[cfg(test)]
mod tests;
