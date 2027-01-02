//! Reads what a model answered. It is paid for by then, so one wrong part does not cost the rest.

use super::Result;
use crate::extract::PARSE_ERROR;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

/// The first JSON object, whatever a model wrote around it. One that was cut off is an error.
pub(crate) fn object(text: &str, limit: usize) -> Result<Map<String, Value>> {
    if text.len() > limit {
        return Err(PARSE_ERROR);
    }
    let mut empty = None;
    let mut cursor = 0;
    while let Some(rel) = text[cursor..].find('{') {
        let at = cursor + rel;
        if !text[at + 1..].trim_start().starts_with(['"', '}']) {
            cursor = at + 1;
            continue;
        }
        let mut stream =
            serde_json::Deserializer::from_str(&text[at..]).into_iter::<Map<String, Value>>();
        match stream.next() {
            Some(Ok(map)) if !map.is_empty() => return Ok(map),
            Some(Ok(map)) => {
                let consumed = stream.byte_offset().max(1);
                empty.get_or_insert(map);
                cursor = at + consumed;
            }
            Some(Err(err)) if err.is_eof() => return Err(PARSE_ERROR),
            _ => cursor = at + 1,
        }
    }
    empty.ok_or(PARSE_ERROR)
}

/// Unknown fields are skipped, and `null` is the same as a field left out.
pub(crate) fn read<T: DeserializeOwned>(value: Value) -> Option<T> {
    let Value::Object(mut fields) = value else {
        return None;
    };
    fields.retain(|_, v| !v.is_null());
    serde_json::from_value(Value::Object(fields)).ok()
}

/// The named parts of an answer, and how much of them could not be used.
pub(crate) struct Parts {
    fields: Map<String, Value>,
    pub known: bool,
    pub dropped: u32,
}
impl Parts {
    pub fn new(fields: Map<String, Value>) -> Self {
        Self {
            known: fields.is_empty(),
            fields,
            dropped: 0,
        }
    }
    fn take(&mut self, names: &[&str]) -> Vec<Value> {
        let found: Vec<_> = names
            .iter()
            .filter_map(|n| self.fields.remove(*n))
            .collect();
        self.known |= !found.is_empty();
        found.into_iter().filter(|v| !v.is_null()).collect()
    }
    pub fn list<T: DeserializeOwned>(
        &mut self,
        names: &[&str],
        most: usize,
        valid: impl Fn(&T) -> bool,
    ) -> Vec<T> {
        let mut kept = vec![];
        for part in self.take(names) {
            let items = match part {
                Value::Array(items) => items,
                other => vec![other],
            };
            for item in items {
                match read(item).filter(&valid) {
                    Some(item) if kept.len() < most => kept.push(item),
                    _ => self.dropped += 1,
                }
            }
        }
        kept
    }
    pub fn one<T: DeserializeOwned>(
        &mut self,
        name: &str,
        valid: impl Fn(&T) -> bool,
    ) -> Option<T> {
        self.list(&[name], 1, valid).pop()
    }
    pub fn ignore(&mut self, name: &str) {
        if self.fields.remove(name).is_some() {
            self.known = true;
        }
    }
}
