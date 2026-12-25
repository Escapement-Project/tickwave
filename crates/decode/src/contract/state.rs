//! A state as bytes: each value's own, one after another, and nothing that names a field or a type,
//! so only the type that wrote them reads them. A whole number is held to what a tick or a count may
//! be as it's written and as it's read back alike, so a state that wouldn't restore is refused where
//! it's written.
//!
//! A tick is written from the last one where that is shorter. A state can hold hundreds, such as the
//! clock's rises a decoder has still to frame, and far into a recording each alone takes five bytes
//! or more that no compression finds again.

use super::State;
use crate::output::Tick;
use serde::{
    Deserialize, Serialize,
    de::{self, DeserializeOwned, IntoDeserializer},
    ser,
};
use std::fmt::{self, Display};

/// 64 bits that are no number, such as a shift register. A state may hold any value of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(into = "u128", try_from = "u128")]
pub struct Raw(pub u64);

impl From<Raw> for u128 {
    fn from(bits: Raw) -> Self {
        bits.0.into()
    }
}

impl TryFrom<u128> for Raw {
    type Error = std::num::TryFromIntError;

    fn try_from(bits: u128) -> Result<Self, Self::Error> {
        bits.try_into().map(Self)
    }
}

/// The furthest from 0 a tick lies, and the most a count is: a sum or difference of two stays in
/// range. A recording's ticks lie within 2^53, moved by an offset of as much.
pub(super) const TICK_BOUND: Tick = 1 << 60;
const COUNT_BOUND: u64 = 1 << 62;

/// Appends `state`'s bytes to `out`, or nothing where it holds what a state may not.
pub(crate) fn write<T: Serialize>(state: &T, out: &mut Vec<u8>) -> Result<(), String> {
    let from = out.len();
    state
        .serialize(&mut Writer { out, last: Last(0) })
        .map_err(|e| {
            out.truncate(from);
            e.to_string()
        })
}

/// The state that `bytes` begin with, and the bytes after it.
pub(crate) fn read<T: DeserializeOwned>(bytes: &[u8]) -> Result<(T, &[u8]), String> {
    let mut from = Reader {
        bytes,
        last: Last(0),
    };
    let state = T::deserialize(&mut from).map_err(|e| e.to_string())?;
    Ok((state, from.bytes))
}

/// The state that all of `bytes` spell: none past its end.
pub(super) fn read_all<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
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

/// What a state may not hold, or its bytes don't spell, and the field it's in.
#[derive(Debug)]
struct Unfit {
    field: Option<&'static str>,
    why: String,
}

impl Unfit {
    #[cold]
    fn new(why: impl Display) -> Self {
        Self {
            field: None,
            why: why.to_string(),
        }
    }

    #[cold]
    fn number(value: impl Display) -> Self {
        Self::new(format_args!(
            "{value} is past what a tick or a count may be: an `Option` says there is none, and \
             `Raw` holds bits"
        ))
    }

    /// In `field`, unless it's in a field inside that one.
    fn within(self, field: Option<&'static str>) -> Self {
        Self {
            field: self.field.or(field),
            ..self
        }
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
        Self::new(why)
    }
}

impl de::Error for Unfit {
    fn custom<T: Display>(why: T) -> Self {
        Self::new(why)
    }
}

fn zigzag(v: i128) -> u128 {
    (v << 1 ^ v >> 127) as u128
}

fn unzigzag(n: u128) -> i128 {
    (n >> 1) as i128 ^ -((n & 1) as i128)
}

fn count(v: u64) -> Result<u64, Unfit> {
    match v <= COUNT_BOUND {
        true => Ok(v),
        false => Err(Unfit::number(v)),
    }
}

/// The tick a next one is written from. A length between two ticks is an `i64` as they are, and is
/// shortest alone: one nearer to 0 leaves the tick before it here for the tick after it.
struct Last(Tick);

impl Last {
    /// `v` as a number: twice its distance from 0, or from the last and 1.
    fn write(&mut self, v: Tick) -> Result<u128, Unfit> {
        self.fits(v)?;
        let (alone, from_last) = (zigzag(v.into()), zigzag((v - self.0).into()));
        let near = from_last < alone;
        self.pass(v, near);
        Ok(alone.min(from_last) << 1 | u128::from(near))
    }

    fn read(&mut self, n: u128) -> Result<Tick, Unfit> {
        let near = n & 1 == 1;
        let from = if near { self.0 } else { 0 };
        let v = (Tick::try_from(unzigzag(n >> 1)).ok()).and_then(|v| v.checked_add(from));
        let v = v.ok_or_else(|| Unfit::new("a number too large for its type"))?;
        self.fits(v)?;
        self.pass(v, near);
        Ok(v)
    }

    fn fits(&self, v: Tick) -> Result<(), Unfit> {
        match (-TICK_BOUND..=TICK_BOUND).contains(&v) {
            true => Ok(()),
            false => Err(Unfit::number(v)),
        }
    }

    fn pass(&mut self, v: Tick, near: bool) {
        if near || v.unsigned_abs() > self.0.unsigned_abs() {
            self.0 = v;
        }
    }
}

// ---- Writing ------------------------------------------------------------------------------------

struct Writer<'a> {
    out: &'a mut Vec<u8>,
    last: Last,
}

impl Writer<'_> {
    /// Seven bits a byte, the lowest first, each byte but the last with its top bit set.
    fn number(&mut self, mut n: u128) {
        while n >= 0x80 {
            self.out.push(n as u8 | 0x80);
            n >>= 7;
        }
        self.out.push(n as u8);
    }

    /// The length of a list or a map, whose members come after it.
    fn length(&mut self, n: Option<usize>) -> Result<(), Unfit> {
        let n = n.ok_or_else(|| Unfit::new("a list that doesn't say how long it is"))?;
        self.number(n as u128);
        Ok(())
    }
}

macro_rules! numbers {
    ($($name:ident($v:ident: $ty:ty) $n:expr;)*) => {
        $(fn $name(self, $v: $ty) -> Result<(), Unfit> {
            self.number($n);
            Ok(())
        })*
    };
}

macro_rules! members {
    ($($name:ident($me:ident $(, $arg:ident: $ty:ty)*) -> $of:ident $begin:block)*) => {
        $(fn $name($me, $($arg: $ty),*) -> Result<Self::$of, Unfit> {
            $begin
            Ok($me)
        })*
    };
}

impl ser::Serializer for &mut Writer<'_> {
    type Ok = ();
    type Error = Unfit;
    type SerializeSeq = Self;
    type SerializeTuple = Self;
    type SerializeTupleStruct = Self;
    type SerializeTupleVariant = Self;
    type SerializeMap = Self;
    type SerializeStruct = Self;
    type SerializeStructVariant = Self;

    fn is_human_readable(&self) -> bool {
        false
    }

    numbers! {
        serialize_bool(v: bool) v.into();
        serialize_i16(v: i16) zigzag(v.into());
        serialize_i32(v: i32) zigzag(v.into());
        serialize_i128(v: i128) zigzag(v);
        serialize_u16(v: u16) v.into();
        serialize_u32(v: u32) v.into();
        serialize_u128(v: u128) v;
        serialize_f32(v: f32) v.to_bits().into();
        serialize_f64(v: f64) v.to_bits().into();
        serialize_char(v: char) v.into();
    }

    fn serialize_u8(self, v: u8) -> Result<(), Unfit> {
        self.out.push(v);
        Ok(())
    }

    fn serialize_i8(self, v: i8) -> Result<(), Unfit> {
        self.serialize_u8(v as u8)
    }

    fn serialize_i64(self, v: i64) -> Result<(), Unfit> {
        let n = self.last.write(v)?;
        self.number(n);
        Ok(())
    }

    fn serialize_u64(self, v: u64) -> Result<(), Unfit> {
        self.number(count(v)?.into());
        Ok(())
    }

    fn serialize_str(self, v: &str) -> Result<(), Unfit> {
        self.serialize_bytes(v.as_bytes())
    }

    fn serialize_bytes(self, v: &[u8]) -> Result<(), Unfit> {
        self.number(v.len() as u128);
        self.out.extend_from_slice(v);
        Ok(())
    }

    fn serialize_none(self) -> Result<(), Unfit> {
        self.serialize_bool(false)
    }

    fn serialize_some<T: ?Sized + Serialize>(self, v: &T) -> Result<(), Unfit> {
        self.number(1);
        v.serialize(self)
    }

    fn serialize_unit(self) -> Result<(), Unfit> {
        Ok(())
    }

    fn serialize_unit_struct(self, _: &'static str) -> Result<(), Unfit> {
        Ok(())
    }

    fn serialize_unit_variant(self, _: &'static str, k: u32, _: &'static str) -> Result<(), Unfit> {
        self.serialize_u32(k)
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        v: &T,
    ) -> Result<(), Unfit> {
        v.serialize(self)
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        k: u32,
        _: &'static str,
        v: &T,
    ) -> Result<(), Unfit> {
        self.number(k.into());
        v.serialize(self)
    }

    members! {
        serialize_seq(self, n: Option<usize>) -> SerializeSeq { self.length(n)?; }
        serialize_map(self, n: Option<usize>) -> SerializeMap { self.length(n)?; }
        serialize_tuple(self, _n: usize) -> SerializeTuple {}
        serialize_tuple_struct(self, _of: &'static str, _n: usize) -> SerializeTupleStruct {}
        serialize_struct(self, _of: &'static str, _n: usize) -> SerializeStruct {}
        serialize_tuple_variant(self, _of: &'static str, k: u32, _as: &'static str, _n: usize)
            -> SerializeTupleVariant { self.number(k.into()); }
        serialize_struct_variant(self, _of: &'static str, k: u32, _as: &'static str, _n: usize)
            -> SerializeStructVariant { self.number(k.into()); }
    }
}

macro_rules! each {
    ($($of:ident: $($name:ident($($field:ident)?))+;)*) => {
        $(impl ser::$of for &mut Writer<'_> {
            type Ok = ();
            type Error = Unfit;

            $(fn $name<T: ?Sized + Serialize>(
                &mut self,
                $($field: &'static str,)?
                v: &T,
            ) -> Result<(), Unfit> {
                v.serialize(&mut **self)$(.map_err(|e| e.within(Some($field))))?
            })+

            fn end(self) -> Result<(), Unfit> {
                Ok(())
            }
        })*
    };
}

each! {
    SerializeSeq: serialize_element();
    SerializeTuple: serialize_element();
    SerializeTupleStruct: serialize_field();
    SerializeTupleVariant: serialize_field();
    SerializeMap: serialize_key() serialize_value();
    SerializeStruct: serialize_field(field);
    SerializeStructVariant: serialize_field(field);
}

// ---- Reading ------------------------------------------------------------------------------------

/// Any bytes read as a state or an error, and take no more memory than they could spell.
struct Reader<'de> {
    bytes: &'de [u8],
    last: Last,
}

impl<'de> Reader<'de> {
    fn take(&mut self, n: usize) -> Result<&'de [u8], Unfit> {
        let ends = || Unfit::new("its bytes end part-way");
        let (taken, rest) = self.bytes.split_at_checked(n).ok_or_else(ends)?;
        self.bytes = rest;
        Ok(taken)
    }

    fn number(&mut self) -> Result<u128, Unfit> {
        let mut n = 0;
        for shift in (0..128).step_by(7) {
            let byte = self.take(1)?[0];
            let bits = u128::from(byte & 0x7F);
            if bits << shift >> shift != bits {
                break;
            }
            n |= bits << shift;
            if byte < 0x80 {
                return Ok(n);
            }
        }
        Err(Unfit::new("a number too large for its type"))
    }

    fn whole<T: TryFrom<u128>>(&mut self) -> Result<T, Unfit> {
        T::try_from(self.number()?).map_err(|_| Unfit::new("a number too large for its type"))
    }

    fn signed<T: TryFrom<i128>>(&mut self) -> Result<T, Unfit> {
        T::try_from(unzigzag(self.number()?))
            .map_err(|_| Unfit::new("a number too large for its type"))
    }

    fn flag(&mut self) -> Result<bool, Unfit> {
        match self.number()? {
            0 => Ok(false),
            1 => Ok(true),
            n => Err(Unfit::new(format_args!("{n} where a 0 or a 1 stands"))),
        }
    }

    /// The length of a list or a map: no longer than the bytes left, since each member takes one.
    fn length(&mut self) -> Result<usize, Unfit> {
        let n: usize = self.whole()?;
        match n <= self.bytes.len() {
            true => Ok(n),
            false => Err(Unfit::new("a list longer than its bytes")),
        }
    }

    fn block(&mut self) -> Result<&'de [u8], Unfit> {
        let n = self.length()?;
        self.take(n)
    }

    fn text(&mut self) -> Result<&'de str, Unfit> {
        std::str::from_utf8(self.block()?).map_err(Unfit::new)
    }

    fn members<'a>(&'a mut self, left: usize, names: &'static [&'static str]) -> Members<'a, 'de> {
        Members {
            from: self,
            left,
            names: names.iter(),
        }
    }
}

/// The members of a list, a map or a struct, the last with their names.
struct Members<'a, 'de> {
    from: &'a mut Reader<'de>,
    left: usize,
    names: std::slice::Iter<'static, &'static str>,
}

impl<'de> de::SeqAccess<'de> for Members<'_, 'de> {
    type Error = Unfit;

    fn next_element_seed<T: de::DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, Unfit> {
        let Some(left) = self.left.checked_sub(1) else {
            return Ok(None);
        };
        self.left = left;
        let name = self.names.next().copied();
        let member = seed.deserialize(&mut *self.from);
        member.map(Some).map_err(|e| e.within(name))
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.left)
    }
}

impl<'de> de::MapAccess<'de> for Members<'_, 'de> {
    type Error = Unfit;

    fn next_key_seed<K: de::DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Unfit> {
        de::SeqAccess::next_element_seed(self, seed)
    }

    fn next_value_seed<V: de::DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, Unfit> {
        seed.deserialize(&mut *self.from)
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.left)
    }
}

macro_rules! reads {
    ($($name:ident => $visit:ident $(($($arg:ident: $ty:ty),*))? = $from:ident => $v:expr;)*) => {
        $(fn $name<V: de::Visitor<'de>>(
            self,
            $($($arg: $ty,)*)?
            visitor: V,
        ) -> Result<V::Value, Unfit> {
            let $from = self;
            visitor.$visit($v)
        })*
    };
}

impl<'de> de::Deserializer<'de> for &mut Reader<'de> {
    type Error = Unfit;

    fn is_human_readable(&self) -> bool {
        false
    }

    reads! {
        deserialize_bool => visit_bool = r => r.flag()?;
        deserialize_i8 => visit_i8 = r => r.take(1)?[0] as i8;
        deserialize_i16 => visit_i16 = r => r.signed()?;
        deserialize_i32 => visit_i32 = r => r.signed()?;
        deserialize_i64 => visit_i64 = r => { let n = r.number()?; r.last.read(n)? };
        deserialize_i128 => visit_i128 = r => r.signed()?;
        deserialize_u8 => visit_u8 = r => r.take(1)?[0];
        deserialize_u16 => visit_u16 = r => r.whole()?;
        deserialize_u32 => visit_u32 = r => r.whole()?;
        deserialize_u64 => visit_u64 = r => count(r.whole()?)?;
        deserialize_u128 => visit_u128 = r => r.number()?;
        deserialize_f32 => visit_f32 = r => f32::from_bits(r.whole()?);
        deserialize_f64 => visit_f64 = r => f64::from_bits(r.whole()?);
        deserialize_str => visit_borrowed_str = r => r.text()?;
        deserialize_string => visit_borrowed_str = r => r.text()?;
        deserialize_bytes => visit_borrowed_bytes = r => r.block()?;
        deserialize_byte_buf => visit_borrowed_bytes = r => r.block()?;
        deserialize_newtype_struct => visit_newtype_struct(_of: &'static str) = r => r;
        deserialize_seq => visit_seq = r => { let n = r.length()?; r.members(n, &[]) };
        deserialize_map => visit_map = r => { let n = r.length()?; r.members(n, &[]) };
        deserialize_tuple => visit_seq(n: usize) = r => r.members(n, &[]);
        deserialize_tuple_struct => visit_seq(_of: &'static str, n: usize) = r => r.members(n, &[]);
        deserialize_struct => visit_seq(_of: &'static str, names: &'static [&'static str]) = r
            => r.members(names.len(), names);
        deserialize_enum => visit_enum(_of: &'static str, _as: &'static [&'static str]) = r => r;
    }

    fn deserialize_char<V: de::Visitor<'de>>(self, visitor: V) -> Result<V::Value, Unfit> {
        let v = char::from_u32(self.whole()?);
        visitor.visit_char(v.ok_or_else(|| Unfit::new("a number that is no character"))?)
    }

    fn deserialize_option<V: de::Visitor<'de>>(self, visitor: V) -> Result<V::Value, Unfit> {
        match self.flag()? {
            true => visitor.visit_some(self),
            false => visitor.visit_none(),
        }
    }

    fn deserialize_unit<V: de::Visitor<'de>>(self, visitor: V) -> Result<V::Value, Unfit> {
        visitor.visit_unit()
    }

    fn deserialize_unit_struct<V: de::Visitor<'de>>(
        self,
        _: &'static str,
        visitor: V,
    ) -> Result<V::Value, Unfit> {
        visitor.visit_unit()
    }

    fn deserialize_any<V: de::Visitor<'de>>(self, _: V) -> Result<V::Value, Unfit> {
        Err(Unfit::new(
            "a type that asks what comes next, as `flatten` and `untagged` do: a state doesn't say",
        ))
    }

    serde::forward_to_deserialize_any! { identifier ignored_any }
}

impl<'de> de::EnumAccess<'de> for &mut Reader<'de> {
    type Error = Unfit;
    type Variant = Self;

    fn variant_seed<V: de::DeserializeSeed<'de>>(self, seed: V) -> Result<(V::Value, Self), Unfit> {
        let k: u32 = self.whole()?;
        let k: de::value::U32Deserializer<Unfit> = k.into_deserializer();
        Ok((seed.deserialize(k)?, self))
    }
}

impl<'de> de::VariantAccess<'de> for &mut Reader<'de> {
    type Error = Unfit;

    fn unit_variant(self) -> Result<(), Unfit> {
        Ok(())
    }

    fn newtype_variant_seed<T: de::DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, Unfit> {
        seed.deserialize(self)
    }

    fn tuple_variant<V: de::Visitor<'de>>(self, n: usize, visitor: V) -> Result<V::Value, Unfit> {
        visitor.visit_seq(self.members(n, &[]))
    }

    fn struct_variant<V: de::Visitor<'de>>(
        self,
        names: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Unfit> {
        visitor.visit_seq(self.members(names.len(), names))
    }
}
