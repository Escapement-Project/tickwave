//! A state as bytes: postcard's encoding, each whole number held to what a tick or a count may be.
//! It is held to that as it's written and as it's read back alike, so a state that wouldn't restore
//! is refused where it's written.

use super::State;
use serde::{Deserialize, Serialize, de::DeserializeOwned, ser};
use std::fmt::{self, Display};

/// 64 bits that are no number, such as a shift register. A state may hold any value of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename = "tickwave::Raw")]
pub struct Raw(pub u64);

const RAW: &str = "tickwave::Raw";

/// The furthest from 0 a tick lies, and the most a count is: a sum or difference of two stays in
/// range. A recording's ticks lie within 2^53, moved by an offset of as much.
const TICK_BOUND: i64 = 1 << 60;
const COUNT_BOUND: u64 = 1 << 62;

/// Appends `state`'s bytes to `out`.
pub(super) fn write<T: Serialize>(state: &T, out: &mut Vec<u8>) -> Result<(), String> {
    state.serialize(Bounds).map_err(|e| e.to_string())?;
    let bytes = postcard::to_allocvec(state).map_err(|e| e.to_string())?;
    out.extend_from_slice(&bytes);
    Ok(())
}

/// The state that `bytes` begin with, and the bytes after it.
pub(super) fn read<T: Serialize + DeserializeOwned>(bytes: &[u8]) -> Result<(T, &[u8]), String> {
    let (state, rest) = postcard::take_from_bytes::<T>(bytes).map_err(|e| e.to_string())?;
    state.serialize(Bounds).map_err(|e| e.to_string())?;
    Ok((state, rest))
}

/// The state that all of `bytes` spell: none past its end.
pub(super) fn read_all<T: Serialize + DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    match read(bytes)? {
        (state, []) => Ok(state),
        (_, rest) => Err(format!("{} bytes past the state's end", rest.len())),
    }
}

/// Whether `state` can be written and read back, and gives the same bytes then: a `HashMap` doesn't.
/// Nothing asks this of a decoder as it runs, so its tests should, of the states it comes to.
pub fn writes_the_same<S: State>(state: &S) -> Result<(), String> {
    let (mut first, mut again) = (vec![], vec![]);
    write(state, &mut first)?;
    write(&read_all::<S>(&first)?, &mut again)?;
    match first == again {
        true => Ok(()),
        false => Err("its bytes change when they are read and written again".into()),
    }
}

/// What a state may not hold, and the field it's in.
#[derive(Debug)]
struct Unfit {
    field: Option<&'static str>,
    why: String,
}

impl Unfit {
    #[cold]
    fn number(value: impl Display) -> Self {
        ser::Error::custom(format_args!(
            "{value} is past what a tick or a count may be: an `Option` says there is none, and \
             `Raw` holds bits"
        ))
    }
}

impl Display for Unfit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.field {
            Some(field) => write!(f, "the state's `{field}`: {}", self.why),
            None => write!(f, "the state: {}", self.why),
        }
    }
}

impl std::error::Error for Unfit {}

impl ser::Error for Unfit {
    fn custom<T: Display>(why: T) -> Self {
        Self {
            field: None,
            why: why.to_string(),
        }
    }
}

type Held = Result<(), Unfit>;

/// Walks a state and writes nothing.
#[derive(Clone, Copy)]
struct Bounds;

macro_rules! any {
    ($($name:ident($ty:ty))*) => {
        $(fn $name(self, _: $ty) -> Held {
            Ok(())
        })*
    };
}

macro_rules! walk {
    ($($name:ident($($arg:ty),*) -> $walker:ident;)*) => {
        $(fn $name(self, $(_: $arg),*) -> Result<Self::$walker, Unfit> {
            Ok(self)
        })*
    };
}

impl ser::Serializer for Bounds {
    type Ok = ();
    type Error = Unfit;
    type SerializeSeq = Self;
    type SerializeTuple = Self;
    type SerializeTupleStruct = Self;
    type SerializeTupleVariant = Self;
    type SerializeMap = Self;
    type SerializeStruct = Self;
    type SerializeStructVariant = Self;

    any! {
        serialize_bool(bool)
        serialize_i8(i8)
        serialize_i16(i16)
        serialize_i32(i32)
        serialize_i128(i128)
        serialize_u8(u8)
        serialize_u16(u16)
        serialize_u32(u32)
        serialize_u128(u128)
        serialize_f32(f32)
        serialize_f64(f64)
        serialize_char(char)
        serialize_str(&str)
        serialize_bytes(&[u8])
        serialize_unit_struct(&'static str)
    }

    fn serialize_i64(self, v: i64) -> Held {
        match (-TICK_BOUND..=TICK_BOUND).contains(&v) {
            true => Ok(()),
            false => Err(Unfit::number(v)),
        }
    }

    fn serialize_u64(self, v: u64) -> Held {
        match v <= COUNT_BOUND {
            true => Ok(()),
            false => Err(Unfit::number(v)),
        }
    }

    fn serialize_unit(self) -> Held {
        Ok(())
    }

    fn serialize_none(self) -> Held {
        Ok(())
    }

    fn serialize_some<T: ?Sized + Serialize>(self, v: &T) -> Held {
        v.serialize(self)
    }

    fn serialize_unit_variant(self, _: &'static str, _: u32, _: &'static str) -> Held {
        Ok(())
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(self, name: &'static str, v: &T) -> Held {
        match name {
            RAW => Ok(()),
            _ => v.serialize(self),
        }
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        v: &T,
    ) -> Held {
        v.serialize(self)
    }

    walk! {
        serialize_seq(Option<usize>) -> SerializeSeq;
        serialize_tuple(usize) -> SerializeTuple;
        serialize_tuple_struct(&'static str, usize) -> SerializeTupleStruct;
        serialize_tuple_variant(&'static str, u32, &'static str, usize) -> SerializeTupleVariant;
        serialize_map(Option<usize>) -> SerializeMap;
        serialize_struct(&'static str, usize) -> SerializeStruct;
        serialize_struct_variant(&'static str, u32, &'static str, usize) -> SerializeStructVariant;
    }
}

macro_rules! members {
    ($($of:ident: $($name:ident)+;)*) => {
        $(impl ser::$of for Bounds {
            type Ok = ();
            type Error = Unfit;

            $(fn $name<T: ?Sized + Serialize>(&mut self, v: &T) -> Held {
                v.serialize(*self)
            })+

            fn end(self) -> Held {
                Ok(())
            }
        })*
    };
}

members! {
    SerializeSeq: serialize_element;
    SerializeTuple: serialize_element;
    SerializeTupleStruct: serialize_field;
    SerializeTupleVariant: serialize_field;
    SerializeMap: serialize_key serialize_value;
}

macro_rules! named_members {
    ($($of:ident)*) => {
        $(impl ser::$of for Bounds {
            type Ok = ();
            type Error = Unfit;

            fn serialize_field<T: ?Sized + Serialize>(
                &mut self,
                field: &'static str,
                v: &T,
            ) -> Held {
                v.serialize(*self).map_err(|e| Unfit {
                    field: e.field.or(Some(field)),
                    ..e
                })
            }

            fn end(self) -> Held {
                Ok(())
            }
        })*
    };
}

named_members!(SerializeStruct SerializeStructVariant);
