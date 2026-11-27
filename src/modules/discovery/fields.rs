//! Reading and building Services object values for Discovery requests, results and checks.
//!
//! Callers: the request, response and check codecs of this module. Objects must have unique field names; every accessor
//! requires the exact logical type, and fixed-size byte fields their exact length.
use super::error::Error;
use crate::modules::services::value::Value;

/// The fields of one object value with unique names.
pub(crate) struct Fields<'a>(pub(crate) &'a [(String, Value)]);

impl<'a> Fields<'a> {
    /// The fields of an object value.
    /// # Errors
    /// `Invalid` for a non-object or a repeated field name.
    pub(crate) fn new(value: &'a Value) -> Result<Self, Error> {
        let Value::Object(fields) = value else {
            return Err(Error::Invalid);
        };
        for (index, (name, _)) in fields.iter().enumerate() {
            if fields[..index].iter().any(|(other, _)| other == name) {
                return Err(Error::Invalid);
            }
        }
        Ok(Self(fields))
    }

    /// The value of a field, if present.
    pub(crate) fn get(&self, name: &str) -> Option<&'a Value> {
        self.0.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    /// Whether a field is present.
    pub(crate) fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    /// Reject any present field of `known` that is not in `allowed`: a known field of another operation is forbidden, while
    /// unknown extension fields follow the Services compatible-extension rule and are ignored.
    pub(crate) fn only(&self, known: &[&str], allowed: &[&str]) -> Result<(), Error> {
        let forbidden = self
            .0
            .iter()
            .any(|(name, _)| known.contains(&name.as_str()) && !allowed.contains(&name.as_str()));
        if forbidden {
            Err(Error::Invalid)
        } else {
            Ok(())
        }
    }

    /// A string field.
    pub(crate) fn text(&self, name: &str) -> Result<&'a str, Error> {
        match self.get(name) {
            Some(Value::String(s)) => Ok(s),
            _ => Err(Error::Invalid),
        }
    }

    /// A bytes field of any length.
    pub(crate) fn bytes(&self, name: &str) -> Result<&'a [u8], Error> {
        match self.get(name) {
            Some(Value::Bytes(b)) => Ok(b),
            _ => Err(Error::Invalid),
        }
    }

    /// A bytes field of exactly N bytes.
    pub(crate) fn array<const N: usize>(&self, name: &str) -> Result<[u8; N], Error> {
        self.bytes(name)?.try_into().map_err(|_| Error::Invalid)
    }

    /// An optional bytes field of exactly N bytes.
    pub(crate) fn optional_array<const N: usize>(
        &self,
        name: &str,
    ) -> Result<Option<[u8; N]>, Error> {
        if self.has(name) {
            self.array(name).map(Some)
        } else {
            Ok(None)
        }
    }

    /// An array of bytes values.
    pub(crate) fn byte_list(&self, name: &str) -> Result<Vec<&'a [u8]>, Error> {
        self.list(name)?
            .iter()
            .map(|item| match item {
                Value::Bytes(b) => Ok(b.as_slice()),
                _ => Err(Error::Invalid),
            })
            .collect()
    }

    /// An array field.
    pub(crate) fn list(&self, name: &str) -> Result<&'a [Value], Error> {
        match self.get(name) {
            Some(Value::Array(items)) => Ok(items),
            _ => Err(Error::Invalid),
        }
    }

    /// A uint64 field.
    pub(crate) fn u64(&self, name: &str) -> Result<u64, Error> {
        match self.get(name) {
            Some(Value::Uint64(n)) => Ok(*n),
            _ => Err(Error::Invalid),
        }
    }

    /// A bool field.
    pub(crate) fn bool(&self, name: &str) -> Result<bool, Error> {
        match self.get(name) {
            Some(Value::Bool(b)) => Ok(*b),
            _ => Err(Error::Invalid),
        }
    }

    /// A uint32 field.
    pub(crate) fn u32(&self, name: &str) -> Result<u32, Error> {
        match self.get(name) {
            Some(Value::Uint32(n)) => Ok(*n),
            _ => Err(Error::Invalid),
        }
    }
}

/// A builder of an object value in field order.
pub(crate) struct Out(Vec<(String, Value)>);

impl Out {
    /// An empty object.
    pub(crate) fn new() -> Self {
        Self(Vec::new())
    }
    /// Append any value.
    pub(crate) fn value(&mut self, name: &str, value: Value) {
        self.0.push((name.into(), value));
    }
    /// Append a string.
    pub(crate) fn text(&mut self, name: &str, value: &str) {
        self.value(name, Value::String(value.into()));
    }
    /// Append bytes.
    pub(crate) fn bytes(&mut self, name: &str, value: &[u8]) {
        self.value(name, Value::Bytes(value.to_vec()));
    }
    /// Append an array of bytes values.
    pub(crate) fn byte_list<'b>(&mut self, name: &str, items: impl IntoIterator<Item = &'b [u8]>) {
        let items = items
            .into_iter()
            .map(|b| Value::Bytes(b.to_vec()))
            .collect();
        self.value(name, Value::Array(items));
    }
    /// Append a uint64.
    pub(crate) fn u64(&mut self, name: &str, value: u64) {
        self.value(name, Value::Uint64(value));
    }
    /// Append a bool.
    pub(crate) fn bool(&mut self, name: &str, value: bool) {
        self.value(name, Value::Bool(value));
    }
    /// Append a uint32.
    pub(crate) fn u32(&mut self, name: &str, value: u32) {
        self.value(name, Value::Uint32(value));
    }
    /// The finished object.
    pub(crate) fn finish(self) -> Value {
        Value::Object(self.0)
    }
}
