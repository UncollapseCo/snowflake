use std::error::Error;
#[cfg(feature = "sqlx")]
use std::num::NonZeroI64;
use std::num::{NonZero, NonZeroU64};
use std::ops::{Deref, DerefMut};
use std::sync::Mutex;
use std::{
    fmt::{Debug, Display, Formatter},
    str::FromStr,
    thread,
    time::Duration,
    time::SystemTime,
};

// use chrono::{DateTime, TimeZone, Utc};
// use lazy_static::lazy_static;

#[cfg(feature = "sqlx")]
use byteorder::{BigEndian, ByteOrder};
#[cfg(feature = "sqlx")]
use sqlx::error::BoxDynError;
#[cfg(feature = "sqlx")]
use sqlx::{Decode, Encode, Type, postgres::PgHasArrayType, postgres::PgValueFormat};

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};
#[cfg(feature = "serde")]
use serde_json::Value;

#[cfg(feature = "scylla")]
use scylla::deserialize::value::DeserializeValue;
#[cfg(feature = "scylla")]
use scylla::serialize::value::SerializeValue;

pub mod prost_ty;

pub const EPOCH: u64 = 1735689600000;

pub use prost_derive::Message;
pub use prost_ty::BetterString;

#[cfg(feature = "derive")]
pub use bytes;
#[cfg(feature = "derive")]
pub use snowflake_prost_derive::include_proto; // reexport bytes for derive to use

pub trait Marker: Clone + Copy + PartialEq + Eq + PartialOrd + Ord + Send + Sync {
    fn marker() -> &'static str {
        std::any::type_name::<Self>()
    }
}

#[macro_export]
macro_rules! marker {
    ($name:ident) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name;

        impl snowflake::Marker for $name {
            fn marker() -> &'static str {
                stringify!($name)
            }
        }
    };
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Snowflake<T: Marker> {
    pub(crate) id: NonZero<u64>,
    _a: std::marker::PhantomData<T>,
}

#[cfg(feature = "serde")]
impl<T: Marker> Serialize for Snowflake<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.id.to_string().as_str())
    }
}

#[cfg(feature = "serde")]
impl<'a, T: Marker> Deserialize<'a> for Snowflake<T> {
    fn deserialize<D: serde::Deserializer<'a>>(deserializer: D) -> Result<Self, D::Error> {
        let helper: Value = Deserialize::deserialize(deserializer)?;

        if let Value::String(s) = helper {
            Ok(Snowflake::new(s.parse().map_err(serde::de::Error::custom)?)
                .map_err(serde::de::Error::custom)?)
        } else if let Value::Number(n) = helper {
            Ok(Snowflake::new(
                n.as_u64()
                    .ok_or_else(|| serde::de::Error::custom("Invalid number"))?,
            )
            .map_err(serde::de::Error::custom)?)
        } else {
            Err(serde::de::Error::custom("Invalid type"))
        }
    }
}

#[cfg(feature = "scylla")]
impl<T: Marker> SerializeValue for Snowflake<T> {
    fn serialize<'b>(
        &self,
        typ: &scylla::frame::response::result::ColumnType,
        writer: scylla::serialize::writers::CellWriter<'b>,
    ) -> Result<
        scylla::serialize::writers::WrittenCellProof<'b>,
        scylla::serialize::SerializationError,
    > {
        // return serializevalue serialize of the underlying u64
        <i64 as SerializeValue>::serialize(&(self.id.get() as i64), typ, writer)
    }
}

#[cfg(feature = "scylla")]
#[derive(Debug)]
pub struct SnowflakeDeserializationError(&'static str);

#[cfg(feature = "scylla")]
impl Display for SnowflakeDeserializationError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[cfg(feature = "scylla")]
impl std::error::Error for SnowflakeDeserializationError {}

#[cfg(feature = "scylla")]
impl<'a, 'b, T: Marker> DeserializeValue<'a, 'b> for Snowflake<T> {
    fn type_check(
        typ: &scylla::frame::response::result::ColumnType,
    ) -> Result<(), scylla::deserialize::TypeCheckError> {
        <i64 as DeserializeValue>::type_check(typ)
    }

    fn deserialize(
        typ: &'b scylla::frame::response::result::ColumnType<'b>,
        v: Option<scylla::deserialize::FrameSlice<'a>>,
    ) -> Result<Self, scylla::deserialize::DeserializationError> {
        // deserialize into i64 first
        let i = <i64 as DeserializeValue>::deserialize(typ, v)?;

        if i < 0 {
            return Err(scylla::deserialize::DeserializationError::new(
                SnowflakeDeserializationError("Snowflakes cannot be negative"),
            ));
        }

        if i == 0 {
            return Err(scylla::deserialize::DeserializationError::new(
                SnowflakeDeserializationError("Snowflakes cannot be zero"),
            ));
        }

        Ok(Snowflake::new(i as u64).unwrap())
    }
}

impl<T: Marker> Debug for Snowflake<T> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&self.id(), f)
    }
}

pub type DefaultMarker = ();

impl Marker for () {
    fn marker() -> &'static str {
        "()"
    }
}

#[derive(Debug)]
pub enum SnowflakeError {
    Zero,
    Negative(i64),
    NotANumber(String),
}

impl Display for SnowflakeError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            SnowflakeError::Zero => write!(f, "Snowflake cannot be zero"),
            SnowflakeError::Negative(n) => write!(f, "Snowflake cannot be negative, got {}", n),
            SnowflakeError::NotANumber(s) => write!(f, "Failed to parse as number: {}", s),
        }
    }
}

impl Error for SnowflakeError {}

impl<T: Marker> Snowflake<T> {
    pub fn new(id: u64) -> Result<Snowflake<T>, SnowflakeError> {
        let nz = NonZeroU64::new(id).ok_or(SnowflakeError::Zero)?;
        Ok(Snowflake {
            id: nz,
            _a: std::marker::PhantomData,
        })
    }

    pub const fn new_const(id: u64) -> Result<Snowflake<T>, SnowflakeError> {
        match NonZeroU64::new(id) {
            Some(nz) => Ok(Snowflake {
                id: nz,
                _a: std::marker::PhantomData,
            }),
            None => Err(SnowflakeError::Zero),
        }
    }

    /// # Safety
    ///
    /// caller must ensure that id is not zero - directly uses NonZeroU64::new_unchecked
    pub unsafe fn new_unchecked(id: u64) -> Snowflake<T> {
        Snowflake {
            id: NonZeroU64::new_unchecked(id),
            _a: std::marker::PhantomData,
        }
    }

    pub fn id(&self) -> u64 {
        self.id.get()
    }

    pub fn timestamp(&self) -> u64 {
        EPOCH + (self.id() >> 22)
    }

    // pub fn utc(&self) -> DateTime<Utc> {
    //     let timestamp = self.timestamp() + EPOCH;
    //     Utc.timestamp_millis_opt(timestamp as i64).unwrap()
    // }

    pub fn worker_id(&self) -> u16 {
        ((self.id() >> 12) & 0x3FF) as u16
    }

    pub fn sequence(&self) -> u64 {
        self.id() & 0xFFF
    }

    pub fn convert<U: Marker>(&self) -> Snowflake<U> {
        Snowflake {
            id: self.id,
            _a: std::marker::PhantomData,
        }
    }

    pub fn id_mut(&mut self) -> BorrowedMutSnowflake<'_, T> {
        BorrowedMutSnowflake {
            id: self.id.get(),
            snowflake: self,
        }
    }

    pub fn max() -> Snowflake<T> {
        Snowflake::new_const(u64::MAX).unwrap()
    }
}

pub struct BorrowedMutSnowflake<'a, T: Marker> {
    id: u64,
    snowflake: &'a mut Snowflake<T>,
}

impl<T: Marker> Deref for BorrowedMutSnowflake<'_, T> {
    type Target = u64;

    fn deref(&self) -> &Self::Target {
        &self.id
    }
}

impl<T: Marker> DerefMut for BorrowedMutSnowflake<'_, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.id
    }
}

impl<T: Marker> Drop for BorrowedMutSnowflake<'_, T> {
    fn drop(&mut self) {
        self.snowflake.id = NonZeroU64::new(self.id).unwrap();
    }
}

#[cfg(feature = "sqlx")]
impl<T: Marker> Type<sqlx::Postgres> for Snowflake<T> {
    fn type_info() -> sqlx::postgres::PgTypeInfo {
        sqlx::postgres::PgTypeInfo::with_name("int8")
    }
}

#[cfg(feature = "sqlx")]
impl<'q, T: Marker> Encode<'q, sqlx::Postgres> for Snowflake<T> {
    fn encode_by_ref(
        &self,
        buf: &mut <sqlx::Postgres as sqlx::Database>::ArgumentBuffer<'q>,
    ) -> Result<sqlx::encode::IsNull, BoxDynError> {
        buf.extend(&self.id.get().to_be_bytes());
        Ok(sqlx::encode::IsNull::No)
    }

    fn produces(&self) -> Option<<sqlx::Postgres as sqlx::Database>::TypeInfo> {
        Some(sqlx::postgres::PgTypeInfo::with_name("int8"))
    }
}

#[cfg(feature = "sqlx")]
impl<T: Marker> Decode<'_, sqlx::Postgres> for Snowflake<T> {
    fn decode(
        value: sqlx::postgres::PgValueRef<'_>,
    ) -> Result<Self, Box<dyn std::error::Error + 'static + Send + Sync>> {
        match value.format() {
            PgValueFormat::Binary => Snowflake::new(BigEndian::read_u64(value.as_bytes()?))
                .map_err(|e| e.to_string().into()),
            PgValueFormat::Text => {
                Snowflake::new(value.as_str()?.parse()?).map_err(|e| e.to_string().into())
            }
        }
    }
}

#[cfg(feature = "sqlx")]
impl<T: Marker> PgHasArrayType for Snowflake<T> {
    fn array_type_info() -> sqlx::postgres::PgTypeInfo {
        NonZeroI64::array_type_info()
    }
}

#[cfg(feature = "pyo3")]
mod pyo3 {
    use std::borrow::Cow;

    use crate::{Marker, Snowflake};
    use pyo3::PyResult;
    use pyo3::inspect::types::{ModuleName, TypeInfo};
    use pyo3::types::PyInt;

    impl<'a, T: Marker> ::pyo3::IntoPyObject<'a> for Snowflake<T> {
        type Target = <u64 as pyo3::IntoPyObject<'a>>::Target;

        type Output = <u64 as pyo3::IntoPyObject<'a>>::Output;

        type Error = <u64 as pyo3::IntoPyObject<'a>>::Error;

        fn into_pyobject(self, py: pyo3::Python<'a>) -> Result<Self::Output, Self::Error> {
            <u64 as pyo3::IntoPyObject<'a>>::into_pyobject(self.id(), py)
        }

        fn type_output() -> TypeInfo {
            TypeInfo::Class {
                module: ModuleName::Builtin,
                name: Cow::Borrowed("int"),
                type_vars: vec![],
            }
        }
    }

    impl<'a, 'py, T: Marker> ::pyo3::FromPyObject<'a, 'py> for Snowflake<T> {
        type Error = pyo3::PyErr;

        fn extract(obj: pyo3::Borrowed<'a, 'py, pyo3::PyAny>) -> PyResult<Self> {
            let id: pyo3::Borrowed<'a, 'py, PyInt> = obj.cast()?;
            let id: u64 = id.extract()?;
            Snowflake::new(id).map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))
        }

        fn type_input() -> TypeInfo {
            TypeInfo::Class {
                module: ModuleName::Builtin,
                name: Cow::Borrowed("int"),
                type_vars: vec![],
            }
        }
    }
}

impl<T: Marker> FromStr for Snowflake<T> {
    type Err = SnowflakeError;

    fn from_str(s: &str) -> Result<Self, SnowflakeError> {
        let id = s
            .parse()
            .map_err(|_| SnowflakeError::NotANumber(s.to_owned()))?;

        Snowflake::new(id)
    }
}

impl<T: Marker> Display for Snowflake<T> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.id)
    }
}

impl<T: Marker> TryFrom<u64> for Snowflake<T> {
    type Error = SnowflakeError;

    fn try_from(id: u64) -> Result<Self, Self::Error> {
        Snowflake::new(id)
    }
}

impl<T: Marker> From<i64> for Snowflake<T> {
    fn from(id: i64) -> Self {
        if id < 0 {
            panic!("Snowflake cannot be negative");
        }
        if id == 0 {
            panic!("Snowflake cannot be zero");
        }
        Snowflake::new(id as u64).unwrap()
    }
}

impl<T: Marker> From<Snowflake<T>> for u64 {
    fn from(id: Snowflake<T>) -> u64 {
        id.id()
    }
}

// impl<T: Marker> Default for Snowflake<T> {
//     fn default() -> Self {
//         Snowflake::new_const(u64::MAX).unwrap()
//     }
// }

pub struct SnowflakeGenerator {
    worker_id: u16,
    seq_ts: Mutex<(u16, u64)>,
}

impl SnowflakeGenerator {
    pub fn new(worker_id: u16) -> SnowflakeGenerator {
        SnowflakeGenerator {
            worker_id,
            seq_ts: Mutex::new((0, 0)),
        }
    }

    pub fn generate<T: Marker>(&self) -> Snowflake<T> {
        let mut seq_ts = self.seq_ts.lock().unwrap();

        let mut timestamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;

        timestamp -= EPOCH;

        let (sequence, last_ts) = &mut *seq_ts;

        if timestamp > *last_ts {
            *last_ts = timestamp;
            *sequence = 0;
        } else {
            *sequence += 1;
        }
        let seq = *sequence;
        drop(seq_ts);

        if seq > 4095 {
            thread::sleep(Duration::from_millis(1));
            return self.generate::<T>();
        }

        let id = (timestamp << 22) | ((self.worker_id as u64) << 12) | seq as u64;
        //tracing::info!("Generated Snowflake: {} (ts {}, seq {})", id, timestamp, seq);
        unsafe { Snowflake::new_unchecked(id) }
    }
}
