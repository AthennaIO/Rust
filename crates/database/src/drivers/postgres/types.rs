//! The values of PostgreSQL in their binary form: JSON to the type that PostgreSQL asks for
//! each placeholder, and the bytes of each column back to JSON. Every type is written by
//! hand, so a `numeric` keeps every digit and a type without its own conversion is an error,
//! never bytes of text under another type.

use std::net::IpAddr;
use std::str::FromStr;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use jiff::civil::{Date, DateTime, Time};
use jiff::{Span, Timestamp, ToSpan as _, Unit};
use serde_json::{Number, Value as Json};
use sqlx::TypeInfo as _;
use sqlx::postgres::{PgTypeInfo, PgTypeKind};

use crate::error::ordinal;
use crate::{DatabaseError, Value as Bind};

const BOOL: u32 = 16;
const BYTEA: u32 = 17;
const CHAR: u32 = 18;
const NAME: u32 = 19;
const INT8: u32 = 20;
const INT2: u32 = 21;
const INT4: u32 = 23;
const TEXT: u32 = 25;
const OID: u32 = 26;
const JSON: u32 = 114;
const XML: u32 = 142;
const CIDR: u32 = 650;
const FLOAT4: u32 = 700;
const FLOAT8: u32 = 701;
const UNKNOWN: u32 = 705;
const INET: u32 = 869;
const BPCHAR: u32 = 1042;
const VARCHAR: u32 = 1043;
const DATE: u32 = 1082;
const TIME: u32 = 1083;
const TIMESTAMP: u32 = 1114;
const TIMESTAMPTZ: u32 = 1184;
const INTERVAL: u32 = 1186;
const NUMERIC: u32 = 1700;
const UUID: u32 = 2950;
const JSONB: u32 = 3802;

/// 2000-01-01T00:00:00Z, the start of the dates of PostgreSQL, in microseconds since 1970.
const EPOCH_MICROSECONDS: i64 = 946_684_800_000_000;

/// The kind of value that a type of PostgreSQL holds.
#[derive(Debug, Clone)]
enum Kind {
    Bool,
    Int2,
    Int4,
    Int8,
    Oid,
    Float4,
    Float8,
    Numeric,
    Text,
    Uuid,
    Date,
    Time,
    Timestamp,
    Timestamptz,
    Interval,
    Json,
    Jsonb,
    Bytea,
    Inet { cidr: bool },
    Array(PgTypeInfo),
}

/// The kind of a type, `None` when Athenna does not convert it.
fn kind_of(info: &PgTypeInfo) -> Option<Kind> {
    match info.kind() {
        PgTypeKind::Enum(_) => return Some(Kind::Text),
        PgTypeKind::Domain(base) => return kind_of(base),
        PgTypeKind::Array(element) => return Some(Kind::Array(element.clone())),
        _ => {}
    }

    let kind = match info.oid().map_or(0, |oid| oid.0) {
        BOOL => Kind::Bool,
        INT2 => Kind::Int2,
        INT4 => Kind::Int4,
        INT8 => Kind::Int8,
        OID => Kind::Oid,
        FLOAT4 => Kind::Float4,
        FLOAT8 => Kind::Float8,
        NUMERIC => Kind::Numeric,
        TEXT | VARCHAR | BPCHAR | NAME | CHAR | XML | UNKNOWN => Kind::Text,
        UUID => Kind::Uuid,
        DATE => Kind::Date,
        TIME => Kind::Time,
        TIMESTAMP => Kind::Timestamp,
        TIMESTAMPTZ => Kind::Timestamptz,
        INTERVAL => Kind::Interval,
        JSON => Kind::Json,
        JSONB => Kind::Jsonb,
        BYTEA => Kind::Bytea,
        INET => Kind::Inet { cidr: false },
        CIDR => Kind::Inet { cidr: true },
        _ if info.name().eq_ignore_ascii_case("citext") => Kind::Text,
        _ => return None,
    };

    Some(kind)
}

/// The name of a type for a message, as `uuid` or `integer[]`.
fn type_name(info: &PgTypeInfo) -> String {
    info.name().to_lowercase()
}

/// The bytes of a value for a placeholder of the type, `None` for `NULL`. `position`
/// counts from 1, for the message of an error, which never has the value.
pub(crate) fn encode(
    value: &Bind,
    info: &PgTypeInfo,
    position: usize,
) -> Result<Option<Vec<u8>>, DatabaseError> {
    if value.is_null() {
        return Ok(None);
    }

    let kind = kind_of(info).ok_or_else(|| DatabaseError::UnsupportedType {
        kind: type_name(info),
        place: format!("the {} value", ordinal(position)),
    })?;
    let invalid = || DatabaseError::InvalidValue {
        position: ordinal(position),
        expected: type_name(info),
    };

    encode_kind(value, &kind, position).map_err(|reason| match reason {
        Refused::Invalid => invalid(),
        Refused::Error(error) => error,
    })
}

/// Why a value has no bytes.
enum Refused {
    /// It does not fit the type.
    Invalid,
    /// Something else, already explained.
    Error(DatabaseError),
}

/// The text of a value that is a text, a number or a `bool`, as PostgreSQL reads it.
fn as_text(value: &Bind) -> Option<String> {
    match value {
        Bind::Text(text) => Some(text.trim().to_string()),
        Bind::Int(number) => Some(number.to_string()),
        Bind::UInt(number) => Some(number.to_string()),
        Bind::Float(number) if number.is_nan() => Some("NaN".into()),
        Bind::Float(number) if number.is_infinite() && *number > 0.0 => Some("Infinity".into()),
        Bind::Float(number) if number.is_infinite() => Some("-Infinity".into()),
        Bind::Float(number) => Some(number.to_string()),
        Bind::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

fn encode_kind(value: &Bind, kind: &Kind, position: usize) -> Result<Option<Vec<u8>>, Refused> {
    if value.is_null() {
        return Ok(None);
    }

    let text = || match value {
        Bind::Text(text) => Ok(text.as_str()),
        _ => Err(Refused::Invalid),
    };
    let bytes = match kind {
        Kind::Bool => {
            let flag = match value {
                Bind::Bool(flag) => *flag,
                Bind::Int(0) => false,
                Bind::Int(1) => true,
                Bind::Text(text) => match text.trim().to_ascii_lowercase().as_str() {
                    "t" | "true" | "y" | "yes" | "on" | "1" => true,
                    "f" | "false" | "n" | "no" | "off" | "0" => false,
                    _ => return Err(Refused::Invalid),
                },
                _ => return Err(Refused::Invalid),
            };

            vec![u8::from(flag)]
        }
        Kind::Int2 => i16::try_from(integer(value)?)
            .map_err(|_| Refused::Invalid)?
            .to_be_bytes()
            .to_vec(),
        Kind::Int4 => i32::try_from(integer(value)?)
            .map_err(|_| Refused::Invalid)?
            .to_be_bytes()
            .to_vec(),
        Kind::Int8 => integer(value)?.to_be_bytes().to_vec(),
        Kind::Oid => u32::try_from(integer(value)?)
            .map_err(|_| Refused::Invalid)?
            .to_be_bytes()
            .to_vec(),
        Kind::Float4 => (float(value)? as f32).to_be_bytes().to_vec(),
        Kind::Float8 => float(value)?.to_be_bytes().to_vec(),
        Kind::Numeric => match value {
            Bind::Bool(_) => return Err(Refused::Invalid),
            value => {
                encode_numeric(&as_text(value).ok_or(Refused::Invalid)?).ok_or(Refused::Invalid)?
            }
        },
        Kind::Text => match value {
            Bind::Text(text) => text.as_bytes().to_vec(),
            Bind::Bytes(bytes) => String::from_utf8(bytes.clone())
                .map_err(|_| Refused::Invalid)?
                .into_bytes(),
            Bind::List(_) | Bind::Json(_) => value
                .to_json()
                .ok_or(Refused::Invalid)?
                .to_string()
                .into_bytes(),
            value => as_text(value).ok_or(Refused::Invalid)?.into_bytes(),
        },
        Kind::Uuid => match value {
            Bind::Bytes(bytes) if bytes.len() == 16 => bytes.clone(),
            _ => uuid::Uuid::parse_str(text()?.trim())
                .map_err(|_| Refused::Invalid)?
                .as_bytes()
                .to_vec(),
        },
        Kind::Date => encode_date(text()?).ok_or(Refused::Invalid)?,
        Kind::Time => {
            let time = Time::from_str(text()?.trim()).map_err(|_| Refused::Invalid)?;
            let micros = Time::midnight().duration_until(time).as_micros();

            i64::try_from(micros)
                .map_err(|_| Refused::Invalid)?
                .to_be_bytes()
                .to_vec()
        }
        Kind::Timestamp => encode_timestamp(text()?).ok_or(Refused::Invalid)?,
        Kind::Timestamptz => encode_timestamptz(text()?).ok_or(Refused::Invalid)?,
        Kind::Interval => encode_interval(text()?).ok_or(Refused::Invalid)?,
        Kind::Json | Kind::Jsonb => {
            // A text is JSON already, as the text of `serde_json::to_string()`.
            let json = match value {
                Bind::Text(text) => {
                    serde_json::from_str::<Json>(text).map_err(|_| Refused::Invalid)?;
                    text.clone()
                }
                value => value.to_json().ok_or(Refused::Invalid)?.to_string(),
            };
            let mut bytes = Vec::with_capacity(json.len() + 1);

            if matches!(kind, Kind::Jsonb) {
                bytes.push(1);
            }

            bytes.extend_from_slice(json.as_bytes());
            bytes
        }
        Kind::Bytea => match value {
            Bind::Bytes(bytes) => bytes.clone(),
            Bind::List(items) => items
                .iter()
                .map(|item| match item {
                    Bind::Int(byte) => u8::try_from(*byte).map_err(|_| Refused::Invalid),
                    _ => Err(Refused::Invalid),
                })
                .collect::<Result<Vec<u8>, Refused>>()?,
            Bind::Text(text) => match text.strip_prefix("\\x") {
                Some(hex) => decode_hex(hex).ok_or(Refused::Invalid)?,
                None => BASE64.decode(text).map_err(|_| Refused::Invalid)?,
            },
            _ => return Err(Refused::Invalid),
        },
        Kind::Inet { cidr } => encode_inet(text()?, *cidr).ok_or(Refused::Invalid)?,
        Kind::Array(element) => {
            let element_kind = kind_of(element).ok_or_else(|| {
                Refused::Error(DatabaseError::UnsupportedType {
                    kind: type_name(element),
                    place: format!("the {} value", ordinal(position)),
                })
            })?;
            let items: Vec<Bind> = match value {
                Bind::List(items) => items.clone(),
                Bind::Bytes(bytes) => bytes.iter().map(|byte| Bind::Int((*byte).into())).collect(),
                _ => return Err(Refused::Invalid),
            };

            // One dimension: a list inside a list is JSON or nothing.
            if matches!(element_kind, Kind::Array(_))
                || (items.iter().any(|item| matches!(item, Bind::List(_)))
                    && !matches!(element_kind, Kind::Json | Kind::Jsonb))
            {
                return Err(Refused::Invalid);
            }

            let mut bytes = Vec::new();
            let has_null = items.iter().any(Bind::is_null);
            let oid = element.oid().map_or(0, |oid| oid.0);
            let length = i32::try_from(items.len()).map_err(|_| Refused::Invalid)?;

            // One dimension, whether it has a `NULL`, the type of the items, its length,
            // and its first index, 1.
            bytes.extend_from_slice(&1_i32.to_be_bytes());
            bytes.extend_from_slice(&i32::from(has_null).to_be_bytes());
            bytes.extend_from_slice(&oid.to_be_bytes());
            bytes.extend_from_slice(&length.to_be_bytes());
            bytes.extend_from_slice(&1_i32.to_be_bytes());

            for item in &items {
                match encode_kind(item, &element_kind, position)? {
                    Some(item) => {
                        let size = i32::try_from(item.len()).map_err(|_| Refused::Invalid)?;

                        bytes.extend_from_slice(&size.to_be_bytes());
                        bytes.extend_from_slice(&item);
                    }
                    None => bytes.extend_from_slice(&(-1_i32).to_be_bytes()),
                }
            }

            bytes
        }
    };

    Ok(Some(bytes))
}

/// A whole number of a number or a text. A number with a fraction of zero, as `3.0`, is
/// one too.
fn integer(value: &Bind) -> Result<i64, Refused> {
    match value {
        Bind::Int(number) => Ok(*number),
        Bind::UInt(number) => i64::try_from(*number).map_err(|_| Refused::Invalid),
        Bind::Float(number) if number.fract() == 0.0 && number.abs() < 9.0e15 => Ok(*number as i64),
        Bind::Text(text) => text.trim().parse().map_err(|_| Refused::Invalid),
        _ => Err(Refused::Invalid),
    }
}

/// A number of a number or a text, as `NaN` or `Infinity`.
fn float(value: &Bind) -> Result<f64, Refused> {
    match value {
        Bind::Float(number) => Ok(*number),
        Bind::Int(number) => Ok(*number as f64),
        Bind::UInt(number) => Ok(*number as f64),
        Bind::Text(text) => match text.trim() {
            "Infinity" | "infinity" => Ok(f64::INFINITY),
            "-Infinity" | "-infinity" => Ok(f64::NEG_INFINITY),
            text => text.parse().map_err(|_| Refused::Invalid),
        },
        _ => Err(Refused::Invalid),
    }
}

fn epoch() -> DateTime {
    DateTime::constant(2000, 1, 1, 0, 0, 0, 0)
}

fn encode_date(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    let days = match text {
        "infinity" => i32::MAX,
        "-infinity" => i32::MIN,
        _ => {
            let date = Date::from_str(text)
                .or_else(|_| DateTime::from_str(text).map(|time| time.date()))
                .ok()?;

            epoch().date().until((Unit::Day, date)).ok()?.get_days()
        }
    };

    Some(days.to_be_bytes().to_vec())
}

fn encode_timestamp(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    let micros = match text {
        "infinity" => i64::MAX,
        "-infinity" => i64::MIN,
        _ => {
            let time = DateTime::from_str(text)
                .or_else(|_| Date::from_str(text).map(|date| date.at(0, 0, 0, 0)))
                .or_else(|_| {
                    Timestamp::from_str(text)
                        .map(|time| time.to_zoned_datetime(jiff::tz::TimeZone::UTC).datetime())
                })
                .ok()?;

            i64::try_from(epoch().duration_until(time).as_micros()).ok()?
        }
    };

    Some(micros.to_be_bytes().to_vec())
}

/// A text with an offset, as `2024-05-01T10:00:00-03:00`, or without one, in UTC.
fn encode_timestamptz(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    let micros = match text {
        "infinity" => i64::MAX,
        "-infinity" => i64::MIN,
        _ => {
            let time = Timestamp::from_str(text)
                .or_else(|_| {
                    DateTime::from_str(text)
                        .or_else(|_| Date::from_str(text).map(|date| date.at(0, 0, 0, 0)))
                        .and_then(|time| time.to_zoned_datetime(jiff::tz::TimeZone::UTC))
                        .map(|time| time.timestamp())
                })
                .ok()?;

            time.as_microsecond().checked_sub(EPOCH_MICROSECONDS)?
        }
    };

    Some(micros.to_be_bytes().to_vec())
}

/// A text of ISO 8601, as `P1DT2H`, or as `1 day 2 hours`.
fn encode_interval(text: &str) -> Option<Vec<u8>> {
    let span = Span::from_str(text.trim()).ok()?;
    let months = i32::from(span.get_years())
        .checked_mul(12)?
        .checked_add(span.get_months())?;
    let days = span
        .get_weeks()
        .checked_mul(7)?
        .checked_add(span.get_days())?;
    let micros = i64::from(span.get_hours())
        .checked_mul(3_600_000_000)?
        .checked_add(span.get_minutes().checked_mul(60_000_000)?)?
        .checked_add(span.get_seconds().checked_mul(1_000_000)?)?
        .checked_add(span.get_milliseconds().checked_mul(1_000)?)?
        .checked_add(span.get_microseconds())?
        .checked_add(span.get_nanoseconds() / 1_000)?;
    let mut bytes = Vec::with_capacity(16);

    bytes.extend_from_slice(&micros.to_be_bytes());
    bytes.extend_from_slice(&days.to_be_bytes());
    bytes.extend_from_slice(&months.to_be_bytes());
    Some(bytes)
}

fn decode_hex(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }

    (0..hex.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(hex.get(index..index + 2)?, 16).ok())
        .collect()
}

/// An address, as `192.168.0.1` or `10.0.0.0/8`.
fn encode_inet(text: &str, cidr: bool) -> Option<Vec<u8>> {
    let text = text.trim();
    let (address, bits) = match text.split_once('/') {
        Some((address, bits)) => (
            IpAddr::from_str(address).ok()?,
            Some(bits.parse::<u8>().ok()?),
        ),
        None => (IpAddr::from_str(text).ok()?, None),
    };
    let (family, octets): (u8, Vec<u8>) = match address {
        IpAddr::V4(address) => (2, address.octets().to_vec()),
        IpAddr::V6(address) => (3, address.octets().to_vec()),
    };
    let full = u8::try_from(octets.len() * 8).ok()?;
    let bits = bits.unwrap_or(full);

    if bits > full {
        return None;
    }

    let mut bytes = vec![
        family,
        bits,
        u8::from(cidr),
        u8::try_from(octets.len()).ok()?,
    ];

    bytes.extend_from_slice(&octets);
    Some(bytes)
}

/// The binary `numeric` of a decimal text, as `-12.50`, `1e40` or `NaN`, with every digit.
pub(crate) fn encode_numeric(text: &str) -> Option<Vec<u8>> {
    let special = match text.to_ascii_lowercase().as_str() {
        "nan" => Some(0xC000_u16),
        "infinity" | "+infinity" | "inf" => Some(0xD000),
        "-infinity" | "-inf" => Some(0xF000),
        _ => None,
    };

    if let Some(sign) = special {
        let mut bytes = Vec::with_capacity(8);

        bytes.extend_from_slice(&0_i16.to_be_bytes());
        bytes.extend_from_slice(&0_i16.to_be_bytes());
        bytes.extend_from_slice(&sign.to_be_bytes());
        bytes.extend_from_slice(&0_u16.to_be_bytes());
        return Some(bytes);
    }

    let (negative, rest) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let (mantissa, exponent) = match rest.find(['e', 'E']) {
        Some(at) => (&rest[..at], rest[at + 1..].parse::<i64>().ok()?),
        None => (rest, 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));

    if (whole.is_empty() && fraction.is_empty())
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|byte| byte.is_ascii_digit())
    {
        return None;
    }

    // The digits, and where the point goes among them.
    let digits = format!("{whole}{fraction}");
    let point = i64::try_from(whole.len()).ok()?.checked_add(exponent)?;
    let length = i64::try_from(digits.len()).ok()?;

    // PostgreSQL keeps up to 131072 digits before the point and 16383 after it.
    if !(-16_383..=131_072).contains(&point) {
        return None;
    }

    let (whole, fraction) = if point <= 0 {
        (
            String::new(),
            format!("{}{digits}", "0".repeat(usize::try_from(-point).ok()?)),
        )
    } else if point >= length {
        (
            format!(
                "{digits}{}",
                "0".repeat(usize::try_from(point - length).ok()?)
            ),
            String::new(),
        )
    } else {
        let point = usize::try_from(point).ok()?;

        (digits[..point].to_string(), digits[point..].to_string())
    };
    let scale = u16::try_from(fraction.len()).ok()?;
    let whole = whole.trim_start_matches('0');
    let whole = format!("{}{whole}", "0".repeat((4 - whole.len() % 4) % 4));
    let fraction = format!("{fraction}{}", "0".repeat((4 - fraction.len() % 4) % 4));
    let mut groups: Vec<i16> = whole
        .as_bytes()
        .chunks(4)
        .chain(fraction.as_bytes().chunks(4))
        .map(|chunk| {
            chunk
                .iter()
                .fold(0_i16, |group, digit| group * 10 + i16::from(digit - b'0'))
        })
        .collect();
    let mut weight = i64::try_from(whole.len() / 4).ok()? - 1;

    while groups.first() == Some(&0) {
        groups.remove(0);
        weight -= 1;
    }

    while groups.last() == Some(&0) {
        groups.pop();
    }

    if groups.is_empty() {
        weight = 0;
    }

    let sign: u16 = if negative && !groups.is_empty() {
        0x4000
    } else {
        0
    };
    let mut bytes = Vec::with_capacity(8 + groups.len() * 2);

    bytes.extend_from_slice(&i16::try_from(groups.len()).ok()?.to_be_bytes());
    bytes.extend_from_slice(&i16::try_from(weight).ok()?.to_be_bytes());
    bytes.extend_from_slice(&sign.to_be_bytes());
    bytes.extend_from_slice(&scale.to_be_bytes());

    for group in groups {
        bytes.extend_from_slice(&group.to_be_bytes());
    }

    Some(bytes)
}

/// The decimal text of a binary `numeric`, with every digit of its scale.
pub(crate) fn decode_numeric(bytes: &[u8]) -> Option<String> {
    let count = usize::try_from(i16_at(bytes, 0)?).ok()?;
    let weight = i64::from(i16_at(bytes, 2)?);
    let sign = u16_at(bytes, 4)?;
    let scale = usize::from(u16_at(bytes, 6)?);

    match sign {
        0xC000 => return Some("NaN".into()),
        0xD000 => return Some("Infinity".into()),
        0xF000 => return Some("-Infinity".into()),
        _ => {}
    }

    let groups: Vec<i16> = (0..count)
        .map(|index| i16_at(bytes, 8 + index * 2))
        .collect::<Option<_>>()?;
    let group = |index: i64| {
        usize::try_from(index)
            .ok()
            .and_then(|index| groups.get(index).copied())
            .unwrap_or(0)
    };
    let mut text = String::new();

    if sign == 0x4000 {
        text.push('-');
    }

    if weight < 0 {
        text.push('0');
    } else {
        for index in 0..=weight {
            match index {
                0 => text.push_str(&group(index).to_string()),
                _ => text.push_str(&format!("{:04}", group(index))),
            }
        }
    }

    if scale > 0 {
        let mut fraction = String::with_capacity(scale + 4);
        let mut index = weight + 1;

        while fraction.len() < scale {
            fraction.push_str(&format!("{:04}", group(index)));
            index += 1;
        }

        fraction.truncate(scale);
        text.push('.');
        text.push_str(&fraction);
    }

    Some(text)
}

fn i16_at(bytes: &[u8], at: usize) -> Option<i16> {
    Some(i16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn i32_at(bytes: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn i64_at(bytes: &[u8], at: usize) -> Option<i64> {
    Some(i64::from_be_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

/// The JSON of the bytes of a column of the type. `column` names it in an error.
pub(crate) fn decode(bytes: &[u8], info: &PgTypeInfo, column: &str) -> Result<Json, DatabaseError> {
    let kind = kind_of(info).ok_or_else(|| DatabaseError::UnsupportedType {
        kind: type_name(info),
        place: format!(r#"the column "{column}""#),
    })?;

    decode_kind(bytes, &kind).ok_or_else(|| DatabaseError::Decode {
        reason: format!(
            r#"the column "{column}" is not a valid `{}`"#,
            type_name(info)
        ),
    })
}

fn decode_kind(bytes: &[u8], kind: &Kind) -> Option<Json> {
    let value = match kind {
        Kind::Bool => Json::Bool(*bytes.first()? != 0),
        Kind::Int2 => Json::from(i16_at(bytes, 0)?),
        Kind::Int4 => Json::from(i32_at(bytes, 0)?),
        Kind::Int8 => Json::from(i64_at(bytes, 0)?),
        Kind::Oid => Json::from(u32::from_be_bytes(bytes.get(0..4)?.try_into().ok()?)),
        Kind::Float4 => float_value(f64::from(f32::from_be_bytes(
            bytes.get(0..4)?.try_into().ok()?,
        ))),
        Kind::Float8 => float_value(f64::from_be_bytes(bytes.get(0..8)?.try_into().ok()?)),
        Kind::Numeric => Json::String(decode_numeric(bytes)?),
        Kind::Text => Json::String(String::from_utf8(bytes.to_vec()).ok()?),
        Kind::Uuid => Json::String(uuid::Uuid::from_slice(bytes).ok()?.hyphenated().to_string()),
        Kind::Date => Json::String(match i32_at(bytes, 0)? {
            i32::MAX => "infinity".into(),
            i32::MIN => "-infinity".into(),
            days => epoch()
                .date()
                .checked_add(i64::from(days).days())
                .ok()?
                .to_string(),
        }),
        Kind::Time => {
            let micros = i64_at(bytes, 0)?;

            Json::String(match micros {
                86_400_000_000 => "24:00:00".into(),
                micros => Time::midnight()
                    .checked_add(jiff::SignedDuration::from_micros(micros))
                    .ok()?
                    .to_string(),
            })
        }
        Kind::Timestamp => Json::String(match i64_at(bytes, 0)? {
            i64::MAX => "infinity".into(),
            i64::MIN => "-infinity".into(),
            micros => epoch()
                .checked_add(jiff::SignedDuration::from_micros(micros))
                .ok()?
                .to_string(),
        }),
        Kind::Timestamptz => Json::String(match i64_at(bytes, 0)? {
            i64::MAX => "infinity".into(),
            i64::MIN => "-infinity".into(),
            micros => Timestamp::from_microsecond(micros.checked_add(EPOCH_MICROSECONDS)?)
                .ok()?
                .to_string(),
        }),
        Kind::Interval => {
            let micros = i64_at(bytes, 0)?;
            let days = i32_at(bytes, 8)?;
            let months = i32_at(bytes, 12)?;
            let span = Span::new()
                .try_years(months / 12)
                .ok()?
                .try_months(months % 12)
                .ok()?
                .try_days(days)
                .ok()?
                .try_hours(micros / 3_600_000_000)
                .ok()?
                .try_minutes(micros % 3_600_000_000 / 60_000_000)
                .ok()?
                .try_seconds(micros % 60_000_000 / 1_000_000)
                .ok()?
                .try_microseconds(micros % 1_000_000)
                .ok()?;

            Json::String(jiff::fmt::temporal::SpanPrinter::new().span_to_string(&span))
        }
        Kind::Json => serde_json::from_slice(bytes).ok()?,
        Kind::Jsonb => match bytes.split_first()? {
            (1, json) => serde_json::from_slice(json).ok()?,
            _ => return None,
        },
        Kind::Bytea => Json::String(BASE64.encode(bytes)),
        Kind::Inet { cidr } => {
            let [family, bits, _, size, address @ ..] = bytes else {
                return None;
            };
            let address = match (family, size) {
                (2, 4) => IpAddr::from(<[u8; 4]>::try_from(address).ok()?),
                (3, 16) => IpAddr::from(<[u8; 16]>::try_from(address).ok()?),
                _ => return None,
            };
            let full = if address.is_ipv4() { 32 } else { 128 };

            Json::String(match (*cidr, *bits == full) {
                (false, true) => address.to_string(),
                _ => format!("{address}/{bits}"),
            })
        }
        Kind::Array(element) => {
            let element_kind = kind_of(element)?;
            let dimensions = usize::try_from(i32_at(bytes, 0)?).ok()?;

            if dimensions == 0 {
                return Some(Json::Array(Vec::new()));
            }

            let lengths: Vec<usize> = (0..dimensions)
                .map(|dimension| usize::try_from(i32_at(bytes, 12 + dimension * 8)?).ok())
                .collect::<Option<_>>()?;
            let mut at = 12 + dimensions * 8;
            let mut items = Vec::with_capacity(lengths.iter().product());

            for _ in 0..lengths.iter().product::<usize>() {
                let size = i32_at(bytes, at)?;

                at += 4;

                if size < 0 {
                    items.push(Json::Null);
                    continue;
                }

                let size = usize::try_from(size).ok()?;

                items.push(decode_kind(bytes.get(at..at + size)?, &element_kind)?);
                at += size;
            }

            nest(items, &lengths)
        }
    };

    Some(value)
}

/// The items of an array of many dimensions, nested as lists of lists.
fn nest(items: Vec<Json>, lengths: &[usize]) -> Json {
    match lengths {
        [] | [_] => Json::Array(items),
        [_, inner @ ..] => {
            let size: usize = inner.iter().product();
            let mut items = items.into_iter();
            let mut nested = Vec::new();

            while items.len() > 0 {
                nested.push(nest(items.by_ref().take(size.max(1)).collect(), inner));
            }

            Json::Array(nested)
        }
    }
}

/// A number of JSON, or `NaN`, `Infinity` and `-Infinity` as texts, which JSON has not.
fn float_value(number: f64) -> Json {
    match Number::from_f64(number) {
        Some(number) => Json::Number(number),
        None if number.is_nan() => Json::String("NaN".into()),
        None if number > 0.0 => Json::String("Infinity".into()),
        None => Json::String("-Infinity".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numeric(text: &str) -> String {
        encode_numeric(text)
            .and_then(|bytes| decode_numeric(&bytes))
            .unwrap_or_else(|| "refused".into())
    }

    #[test]
    fn numeric_keeps_every_digit() {
        for (text, expected) in [
            ("0", "0"),
            ("12.50", "12.50"),
            ("-12.50", "-12.50"),
            ("0.0015", "0.0015"),
            ("1.5E-3", "0.0015"),
            ("1e40", "10000000000000000000000000000000000000000"),
            (
                "123456789.123456789012345678901234567890",
                "123456789.123456789012345678901234567890",
            ),
            ("00010000", "10000"),
            ("10000.0001", "10000.0001"),
            ("-0.00", "0.00"),
            ("NaN", "NaN"),
            ("Infinity", "Infinity"),
            ("-Infinity", "-Infinity"),
            ("1.2.3", "refused"),
            ("abc", "refused"),
            ("", "refused"),
        ] {
            assert_eq!(numeric(text), expected, "{text}");
        }
    }

    #[test]
    fn inet_round_trips() {
        for (text, cidr, expected) in [
            ("192.168.0.1", false, "192.168.0.1"),
            ("192.168.0.1/24", false, "192.168.0.1/24"),
            ("10.0.0.0/8", true, "10.0.0.0/8"),
            ("::1", false, "::1"),
        ] {
            let bytes = encode_inet(text, cidr).unwrap_or_default();

            assert_eq!(
                decode_kind(&bytes, &Kind::Inet { cidr }),
                Some(Json::String(expected.into()))
            );
        }
    }

    #[test]
    fn dates_round_trip() {
        let date = encode_date("2024-02-29").unwrap_or_default();
        let timestamp = encode_timestamp("2024-02-29 10:20:30.123456").unwrap_or_default();
        let timestamptz = encode_timestamptz("2024-02-29T10:20:30-03:00").unwrap_or_default();
        let interval = encode_interval("P1Y2M3DT4H5M6.5S").unwrap_or_default();

        assert_eq!(
            decode_kind(&date, &Kind::Date),
            Some(Json::from("2024-02-29"))
        );
        assert_eq!(
            decode_kind(&timestamp, &Kind::Timestamp),
            Some(Json::from("2024-02-29T10:20:30.123456"))
        );
        assert_eq!(
            decode_kind(&timestamptz, &Kind::Timestamptz),
            Some(Json::from("2024-02-29T13:20:30Z"))
        );
        assert_eq!(
            decode_kind(&interval, &Kind::Interval),
            Some(Json::from("P1Y2M3DT4H5M6.5S"))
        );
    }

    #[test]
    fn a_text_without_an_offset_is_utc() {
        assert_eq!(
            encode_timestamptz("2024-02-29 10:00:00"),
            encode_timestamptz("2024-02-29T10:00:00Z")
        );
    }
}
