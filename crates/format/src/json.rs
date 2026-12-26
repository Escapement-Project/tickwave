//! JSON read whole before its types are: a line, a header or a file's object, and the first key an
//! object in it names twice, which serde would take the last of.

use std::borrow::Cow;
use std::collections::BTreeSet;

use serde::{Deserialize, de};

/// An annotation line, which is one JSON object: Err where it is none, and the first key an
/// object in it names twice, which a reader refuses as it refuses one in the header.
pub(crate) fn line_object(line: &str) -> Result<Option<String>, serde_json::Error> {
    serde_json::from_str::<Object>(line).map(|Object(AnyValue(twice))| twice)
}

/// The first key an object in `json` names twice, where `json` is a JSON object: a header, a
/// declaration or a bundle's object of files. Err where it doesn't parse whole, a number past an
/// f64's range included, which the typed parse of an unknown key would skip.
pub(crate) fn key_twice(json: &[u8]) -> Result<Option<String>, serde_json::Error> {
    serde_json::from_slice::<Object>(json).map(|Object(AnyValue(twice))| twice)
}

/// A JSON object, and the first key an object in it names twice.
struct Object(AnyValue);

impl<'de> Deserialize<'de> for Object {
    fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_map(Any).map(Object)
    }
}

/// Any JSON value, parsed whole and dropped, and the first key an object in it names twice,
/// which a `serde_json::Value` would take the last of. Not `IgnoredAny`: serde_json skips that
/// without checking a number's range, where a `serde_json::Value` refuses one past an f64's.
pub(crate) struct AnyValue(pub(crate) Option<String>);

impl<'de> Deserialize<'de> for AnyValue {
    fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(Any)
    }
}

/// `AnyValue`'s visitor.
struct Any;

impl<'de> de::Visitor<'de> for Any {
    type Value = AnyValue;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a JSON value")
    }
    fn visit_bool<E>(self, _: bool) -> Result<AnyValue, E> {
        Ok(AnyValue(None))
    }
    fn visit_i64<E>(self, _: i64) -> Result<AnyValue, E> {
        Ok(AnyValue(None))
    }
    fn visit_u64<E>(self, _: u64) -> Result<AnyValue, E> {
        Ok(AnyValue(None))
    }
    fn visit_f64<E>(self, _: f64) -> Result<AnyValue, E> {
        Ok(AnyValue(None))
    }
    fn visit_str<E>(self, _: &str) -> Result<AnyValue, E> {
        Ok(AnyValue(None))
    }
    fn visit_unit<E>(self) -> Result<AnyValue, E> {
        Ok(AnyValue(None))
    }
    fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<AnyValue, A::Error> {
        let mut twice = None;
        while let Some(AnyValue(inner)) = seq.next_element()? {
            twice = twice.or(inner);
        }
        Ok(AnyValue(twice))
    }
    fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<AnyValue, A::Error> {
        let mut keys = Keys::Few(Vec::new());
        let mut twice = None;
        while let Some((Key(key), AnyValue(inner))) = map.next_entry::<Key<'de>, AnyValue>()? {
            if let Some(again) = keys.insert(key) {
                twice.get_or_insert(again.into_owned());
            }
            twice = twice.or(inner);
        }
        Ok(AnyValue(twice))
    }
}

/// A key of an object, borrowed from the JSON text where it holds no escape.
struct Key<'de>(Cow<'de, str>);

impl<'de> Deserialize<'de> for Key<'de> {
    fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Visit;
        impl<'de> de::Visitor<'de> for Visit {
            type Value = Key<'de>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a string")
            }
            fn visit_borrowed_str<E>(self, s: &'de str) -> Result<Key<'de>, E> {
                Ok(Key(Cow::Borrowed(s)))
            }
            fn visit_str<E>(self, s: &str) -> Result<Key<'de>, E> {
                Ok(Key(Cow::Owned(s.to_owned())))
            }
            fn visit_string<E>(self, s: String) -> Result<Key<'de>, E> {
                Ok(Key(Cow::Owned(s)))
            }
        }
        d.deserialize_string(Visit)
    }
}

/// How many of an object's keys are looked through one by one before they go into a set.
const FEW_KEYS: usize = 16;

/// The keys an object has named: a few in order, looked through one by one, as an annotation's
/// or a header's are; past `FEW_KEYS`, a set, so an object of many keys costs what a set does.
/// The set's keys are owned, so it shares its code with the other sets of `String`.
enum Keys<'de> {
    Few(Vec<Cow<'de, str>>),
    Many(BTreeSet<String>),
}

impl<'de> Keys<'de> {
    /// Takes `key` in; gives it back where it was named already.
    fn insert(&mut self, key: Cow<'de, str>) -> Option<Cow<'de, str>> {
        match self {
            Keys::Few(few) if few.contains(&key) => Some(key),
            Keys::Few(few) if few.len() < FEW_KEYS => {
                few.push(key);
                None
            }
            Keys::Few(few) => {
                let mut many = BTreeSet::new();
                for k in few.drain(..) {
                    many.insert(k.into_owned());
                }
                many.insert(key.into_owned());
                *self = Keys::Many(many);
                None
            }
            Keys::Many(many) => {
                let key = key.into_owned();
                if many.contains(&key) {
                    return Some(Cow::Owned(key));
                }
                many.insert(key);
                None
            }
        }
    }
}

/// The generator a bundled file's first line names, where it is a generator's head.
pub(crate) fn head_source(text: &str) -> Option<String> {
    let first = text.lines().next()?;
    let fields: serde_json::Map<String, serde_json::Value> = serde_json::from_str(first).ok()?;
    fields.get("format")?;
    Some(fields.get("source")?.as_str()?.to_owned())
}
