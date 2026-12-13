//! D-Bus Wire Protocol v1 message framing, alignment, and value marshaling/unmarshaling.

use std::collections::HashMap;

use bytes::{BufMut, BytesMut};

use crate::error::DbusError;

/// D-Bus message types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum MessageType {
    /// Method call (`1`).
    MethodCall = 1,
    /// Method return (`2`).
    MethodReturn = 2,
    /// Error reply (`3`).
    Error = 3,
    /// Signal broadcast (`4`).
    Signal = 4,
}

impl MessageType {
    /// Parses a byte into a [`MessageType`].
    ///
    /// # Errors
    /// Returns [`DbusError::Protocol`] for unknown message types.
    pub fn from_u8(v: u8) -> Result<Self, DbusError> {
        match v {
            1 => Ok(Self::MethodCall),
            2 => Ok(Self::MethodReturn),
            3 => Ok(Self::Error),
            4 => Ok(Self::Signal),
            _ => Err(DbusError::Protocol(format!("unknown message type {v}"))),
        }
    }
}

/// D-Bus typed values supporting primitives, arrays, structs, variants, and dict entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DbusValue {
    /// `y` (BYTE)
    Byte(u8),
    /// `b` (BOOLEAN)
    Bool(bool),
    /// `i` (INT32)
    Int32(i32),
    /// `u` (UINT32)
    Uint32(u32),
    /// `x` (INT64)
    Int64(i64),
    /// `t` (UINT64)
    Uint64(u64),
    /// `s` (STRING)
    String(String),
    /// `o` (OBJECT_PATH)
    ObjectPath(String),
    /// `g` (SIGNATURE)
    Signature(String),
    /// `v` (VARIANT)
    Variant(Box<DbusValue>),
    /// `a...` (ARRAY with element signature, e.g. `"s"` or `"(yv)"` or `"{sv}"`)
    Array {
        /// Element type signature.
        elem_sig: String,
        /// Array elements.
        items: Vec<DbusValue>,
    },
    /// `(...)` (STRUCT)
    Struct(Vec<DbusValue>),
    /// `{kv}` (DICT_ENTRY inside an array)
    DictEntry(Box<DbusValue>, Box<DbusValue>),
}

impl DbusValue {
    /// Returns the D-Bus type signature for this value.
    #[must_use]
    pub fn signature(&self) -> String {
        match self {
            Self::Byte(_) => "y".to_string(),
            Self::Bool(_) => "b".to_string(),
            Self::Int32(_) => "i".to_string(),
            Self::Uint32(_) => "u".to_string(),
            Self::Int64(_) => "x".to_string(),
            Self::Uint64(_) => "t".to_string(),
            Self::String(_) => "s".to_string(),
            Self::ObjectPath(_) => "o".to_string(),
            Self::Signature(_) => "g".to_string(),
            Self::Variant(_) => "v".to_string(),
            Self::Array { elem_sig, .. } => format!("a{elem_sig}"),
            Self::Struct(fields) => {
                let inner: String = fields.iter().map(Self::signature).collect();
                format!("({inner})")
            }
            Self::DictEntry(k, v) => format!("{{{}{}}}", k.signature(), v.signature()),
        }
    }

    /// Extracts string slice if `Self::String` or `Self::ObjectPath`.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) | Self::ObjectPath(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Extracts `u64` if `Self::Uint64`.
    #[must_use]
    pub const fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Uint64(v) => Some(*v),
            _ => None,
        }
    }

    /// Extracts `u32` if `Self::Uint32`.
    #[must_use]
    pub const fn as_u32(&self) -> Option<u32> {
        match self {
            Self::Uint32(v) => Some(*v),
            _ => None,
        }
    }

    /// Extracts `bool` if `Self::Bool`.
    #[must_use]
    pub const fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(v) => Some(*v),
            _ => None,
        }
    }
}

/// Decoded D-Bus Wire Protocol v1 message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbusMessage {
    /// Message type.
    pub msg_type: MessageType,
    /// Flags byte (`1` = `NO_REPLY_EXPECTED`).
    pub flags: u8,
    /// Non-zero message serial.
    pub serial: u32,
    /// Object path (`PATH` header field 1).
    pub path: Option<String>,
    /// Interface (`INTERFACE` header field 2).
    pub interface: Option<String>,
    /// Member name (`MEMBER` header field 3).
    pub member: Option<String>,
    /// Error name (`ERROR_NAME` header field 4).
    pub error_name: Option<String>,
    /// Reply serial (`REPLY_SERIAL` header field 5).
    pub reply_serial: Option<u32>,
    /// Destination bus name (`DESTINATION` header field 6).
    pub destination: Option<String>,
    /// Sender bus name (`SENDER` header field 7).
    pub sender: Option<String>,
    /// Body arguments.
    pub body: Vec<DbusValue>,
}

impl DbusMessage {
    /// Creates a new `METHOD_CALL` message.
    #[must_use]
    pub fn method_call(
        serial: u32,
        destination: &str,
        path: &str,
        interface: &str,
        member: &str,
        body: Vec<DbusValue>,
    ) -> Self {
        Self {
            msg_type: MessageType::MethodCall,
            flags: 0,
            serial,
            path: Some(path.to_string()),
            interface: Some(interface.to_string()),
            member: Some(member.to_string()),
            error_name: None,
            reply_serial: None,
            destination: Some(destination.to_string()),
            sender: None,
            body,
        }
    }

    /// Creates a `METHOD_RETURN` reply for a given `METHOD_CALL`.
    #[must_use]
    pub fn method_return(serial: u32, call: &Self, body: Vec<DbusValue>) -> Self {
        Self {
            msg_type: MessageType::MethodReturn,
            flags: 1,
            serial,
            path: None,
            interface: None,
            member: None,
            error_name: None,
            reply_serial: Some(call.serial),
            destination: call.sender.clone(),
            sender: None,
            body,
        }
    }

    /// Creates an `ERROR` reply for a given `METHOD_CALL`.
    #[must_use]
    pub fn error_reply(serial: u32, call: &Self, error_name: &str, message: &str) -> Self {
        Self {
            msg_type: MessageType::Error,
            flags: 1,
            serial,
            path: None,
            interface: None,
            member: None,
            error_name: Some(error_name.to_string()),
            reply_serial: Some(call.serial),
            destination: call.sender.clone(),
            sender: None,
            body: vec![DbusValue::String(message.to_string())],
        }
    }

    /// Creates a `SIGNAL` broadcast message.
    #[must_use]
    pub fn signal(
        serial: u32,
        path: &str,
        interface: &str,
        member: &str,
        body: Vec<DbusValue>,
    ) -> Self {
        Self {
            msg_type: MessageType::Signal,
            flags: 1,
            serial,
            path: Some(path.to_string()),
            interface: Some(interface.to_string()),
            member: Some(member.to_string()),
            error_name: None,
            reply_serial: None,
            destination: None,
            sender: None,
            body,
        }
    }

    /// Encodes this message into D-Bus little-endian wire format.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut body_buf = BytesMut::new();
        let mut body_sig = String::new();
        for val in &self.body {
            body_sig.push_str(&val.signature());
            encode_value(&mut body_buf, val);
        }

        let mut fields = Vec::new();
        if let Some(p) = &self.path {
            fields.push(header_field(1, DbusValue::ObjectPath(p.clone())));
        }
        if let Some(i) = &self.interface {
            fields.push(header_field(2, DbusValue::String(i.clone())));
        }
        if let Some(m) = &self.member {
            fields.push(header_field(3, DbusValue::String(m.clone())));
        }
        if let Some(e) = &self.error_name {
            fields.push(header_field(4, DbusValue::String(e.clone())));
        }
        if let Some(r) = self.reply_serial {
            fields.push(header_field(5, DbusValue::Uint32(r)));
        }
        if let Some(d) = &self.destination {
            fields.push(header_field(6, DbusValue::String(d.clone())));
        }
        if !body_sig.is_empty() {
            fields.push(header_field(8, DbusValue::Signature(body_sig)));
        }

        let mut header_buf = BytesMut::with_capacity(128);
        header_buf.put_u8(b'l'); // Little-endian
        header_buf.put_u8(self.msg_type as u8);
        header_buf.put_u8(self.flags);
        header_buf.put_u8(1); // Protocol version 1
        header_buf.put_u32_le(body_buf.len() as u32);
        header_buf.put_u32_le(self.serial);

        let fields_val = DbusValue::Array {
            elem_sig: "(yv)".to_string(),
            items: fields,
        };
        encode_value(&mut header_buf, &fields_val);
        pad_to(&mut header_buf, 8);

        let mut out = Vec::with_capacity(header_buf.len() + body_buf.len());
        out.extend_from_slice(&header_buf);
        out.extend_from_slice(&body_buf);
        out
    }

    /// Attempts to decode a single D-Bus message from `buf`.
    ///
    /// Returns `Ok(Some((msg, bytes_consumed)))` if a full message is available,
    /// or `Ok(None)` if more bytes are needed.
    ///
    /// # Errors
    /// Returns [`DbusError::Protocol`] if the wire framing or types are invalid.
    pub fn try_decode(buf: &[u8]) -> Result<Option<(Self, usize)>, DbusError> {
        if buf.len() < 16 {
            return Ok(None);
        }
        if buf[0] != b'l' {
            return Err(DbusError::Protocol(format!(
                "unsupported endianness byte: {}",
                buf[0]
            )));
        }
        let msg_type = MessageType::from_u8(buf[1])?;
        let flags = buf[2];
        let version = buf[3];
        if version != 1 {
            return Err(DbusError::Protocol(format!(
                "unsupported protocol version {version}"
            )));
        }

        let body_len = u32::from_le_bytes(buf[4..8].try_into().unwrap()) as usize;
        let serial = u32::from_le_bytes(buf[8..12].try_into().unwrap());
        let fields_len = u32::from_le_bytes(buf[12..16].try_into().unwrap()) as usize;

        let fields_end = 16usize
            .checked_add(fields_len)
            .ok_or_else(|| DbusError::Protocol("header overflow".to_string()))?;
        let header_end = align_up(fields_end, 8);
        let total_len = header_end
            .checked_add(body_len)
            .ok_or_else(|| DbusError::Protocol("message overflow".to_string()))?;

        if buf.len() < total_len {
            return Ok(None);
        }

        let mut pos = 12;
        let fields_val = decode_type(buf, &mut pos, "a(yv)")?;
        let mut header_map: HashMap<u8, DbusValue> = HashMap::new();
        if let DbusValue::Array { items, .. } = fields_val {
            for item in items {
                if let DbusValue::Struct(mut pair) = item
                    && pair.len() == 2
                {
                    let val = pair.pop().unwrap();
                    let code = pair.pop().unwrap();
                    if let (DbusValue::Byte(k), DbusValue::Variant(inner)) = (code, val) {
                        header_map.insert(k, *inner);
                    }
                }
            }
        }

        let path = header_map
            .remove(&1)
            .and_then(|v| v.as_str().map(str::to_string));
        let interface = header_map
            .remove(&2)
            .and_then(|v| v.as_str().map(str::to_string));
        let member = header_map
            .remove(&3)
            .and_then(|v| v.as_str().map(str::to_string));
        let error_name = header_map
            .remove(&4)
            .and_then(|v| v.as_str().map(str::to_string));
        let reply_serial = header_map.remove(&5).and_then(|v| v.as_u32());
        let destination = header_map
            .remove(&6)
            .and_then(|v| v.as_str().map(str::to_string));
        let sender = header_map
            .remove(&7)
            .and_then(|v| v.as_str().map(str::to_string));
        let body_sig = header_map
            .remove(&8)
            .and_then(|v| match v {
                DbusValue::Signature(s) => Some(s),
                _ => None,
            })
            .unwrap_or_default();

        let mut body = Vec::new();
        if !body_sig.is_empty() {
            let mut bpos = header_end;
            let mut sig_rest = body_sig.as_str();
            while !sig_rest.is_empty() {
                let (one_sig, next_rest) = split_first_signature(sig_rest)?;
                body.push(decode_type(buf, &mut bpos, one_sig)?);
                sig_rest = next_rest;
            }
        }

        Ok(Some((
            Self {
                msg_type,
                flags,
                serial,
                path,
                interface,
                member,
                error_name,
                reply_serial,
                destination,
                sender,
                body,
            },
            total_len,
        )))
    }
}

fn header_field(code: u8, val: DbusValue) -> DbusValue {
    DbusValue::Struct(vec![
        DbusValue::Byte(code),
        DbusValue::Variant(Box::new(val)),
    ])
}

const fn align_up(pos: usize, align: usize) -> usize {
    (pos + align - 1) & !(align - 1)
}

fn pad_to(buf: &mut BytesMut, align: usize) {
    let rem = buf.len() % align;
    if rem != 0 {
        for _ in 0..(align - rem) {
            buf.put_u8(0);
        }
    }
}

fn sig_alignment(sig: &str) -> usize {
    match sig.as_bytes().first().copied() {
        Some(b'y' | b'g' | b'v') => 1,
        Some(b'b' | b'i' | b'u' | b's' | b'o' | b'a') => 4,
        Some(b'x' | b't' | b'(' | b'{') => 8,
        _ => 1,
    }
}

fn encode_value(buf: &mut BytesMut, val: &DbusValue) {
    match val {
        DbusValue::Byte(v) => buf.put_u8(*v),
        DbusValue::Bool(v) => {
            pad_to(buf, 4);
            buf.put_u32_le(u32::from(*v));
        }
        DbusValue::Int32(v) => {
            pad_to(buf, 4);
            buf.put_i32_le(*v);
        }
        DbusValue::Uint32(v) => {
            pad_to(buf, 4);
            buf.put_u32_le(*v);
        }
        DbusValue::Int64(v) => {
            pad_to(buf, 8);
            buf.put_i64_le(*v);
        }
        DbusValue::Uint64(v) => {
            pad_to(buf, 8);
            buf.put_u64_le(*v);
        }
        DbusValue::String(s) | DbusValue::ObjectPath(s) => {
            pad_to(buf, 4);
            buf.put_u32_le(s.len() as u32);
            buf.put_slice(s.as_bytes());
            buf.put_u8(0);
        }
        DbusValue::Signature(s) => {
            buf.put_u8(s.len() as u8);
            buf.put_slice(s.as_bytes());
            buf.put_u8(0);
        }
        DbusValue::Variant(inner) => {
            let sig = inner.signature();
            buf.put_u8(sig.len() as u8);
            buf.put_slice(sig.as_bytes());
            buf.put_u8(0);
            encode_value(buf, inner);
        }
        DbusValue::Array { elem_sig, items } => {
            pad_to(buf, 4);
            let len_pos = buf.len();
            buf.put_u32_le(0); // placeholder
            let elem_align = sig_alignment(elem_sig);
            pad_to(buf, elem_align);
            let data_start = buf.len();
            for item in items {
                encode_value(buf, item);
            }
            let byte_len = (buf.len() - data_start) as u32;
            buf[len_pos..len_pos + 4].copy_from_slice(&byte_len.to_le_bytes());
        }
        DbusValue::Struct(fields) => {
            pad_to(buf, 8);
            for f in fields {
                encode_value(buf, f);
            }
        }
        DbusValue::DictEntry(k, v) => {
            pad_to(buf, 8);
            encode_value(buf, k);
            encode_value(buf, v);
        }
    }
}

fn decode_type(buf: &[u8], pos: &mut usize, sig: &str) -> Result<DbusValue, DbusError> {
    let first = sig
        .as_bytes()
        .first()
        .copied()
        .ok_or_else(|| DbusError::Protocol("empty signature".to_string()))?;

    match first {
        b'y' => {
            let v = *buf
                .get(*pos)
                .ok_or_else(|| DbusError::Protocol("unexpected EOF reading byte".to_string()))?;
            *pos += 1;
            Ok(DbusValue::Byte(v))
        }
        b'b' => {
            *pos = align_up(*pos, 4);
            let v = read_u32(buf, pos)?;
            Ok(DbusValue::Bool(v != 0))
        }
        b'i' => {
            *pos = align_up(*pos, 4);
            let slice: [u8; 4] = buf
                .get(*pos..*pos + 4)
                .ok_or_else(|| DbusError::Protocol("EOF reading i32".to_string()))?
                .try_into()
                .unwrap();
            *pos += 4;
            Ok(DbusValue::Int32(i32::from_le_bytes(slice)))
        }
        b'u' => {
            *pos = align_up(*pos, 4);
            Ok(DbusValue::Uint32(read_u32(buf, pos)?))
        }
        b'x' => {
            *pos = align_up(*pos, 8);
            let slice: [u8; 8] = buf
                .get(*pos..*pos + 8)
                .ok_or_else(|| DbusError::Protocol("EOF reading i64".to_string()))?
                .try_into()
                .unwrap();
            *pos += 8;
            Ok(DbusValue::Int64(i64::from_le_bytes(slice)))
        }
        b't' => {
            *pos = align_up(*pos, 8);
            let slice: [u8; 8] = buf
                .get(*pos..*pos + 8)
                .ok_or_else(|| DbusError::Protocol("EOF reading u64".to_string()))?
                .try_into()
                .unwrap();
            *pos += 8;
            Ok(DbusValue::Uint64(u64::from_le_bytes(slice)))
        }
        b's' | b'o' => {
            *pos = align_up(*pos, 4);
            let len = read_u32(buf, pos)? as usize;
            let raw = buf
                .get(*pos..*pos + len)
                .ok_or_else(|| DbusError::Protocol("EOF reading string".to_string()))?;
            let s = std::str::from_utf8(raw)
                .map_err(|e| DbusError::Protocol(format!("invalid UTF-8: {e}")))?
                .to_string();
            *pos += len + 1; // + NUL terminator
            if first == b'o' {
                Ok(DbusValue::ObjectPath(s))
            } else {
                Ok(DbusValue::String(s))
            }
        }
        b'g' => {
            let len = *buf
                .get(*pos)
                .ok_or_else(|| DbusError::Protocol("EOF reading signature".to_string()))?
                as usize;
            *pos += 1;
            let raw = buf
                .get(*pos..*pos + len)
                .ok_or_else(|| DbusError::Protocol("EOF reading signature body".to_string()))?;
            let s = std::str::from_utf8(raw)
                .map_err(|e| DbusError::Protocol(format!("invalid signature UTF-8: {e}")))?
                .to_string();
            *pos += len + 1;
            Ok(DbusValue::Signature(s))
        }
        b'v' => {
            let len = *buf
                .get(*pos)
                .ok_or_else(|| DbusError::Protocol("EOF reading variant sig".to_string()))?
                as usize;
            *pos += 1;
            let raw = buf
                .get(*pos..*pos + len)
                .ok_or_else(|| DbusError::Protocol("EOF reading variant sig body".to_string()))?;
            let inner_sig = std::str::from_utf8(raw)
                .map_err(|e| DbusError::Protocol(format!("invalid variant sig: {e}")))?;
            *pos += len + 1;
            let inner = decode_type(buf, pos, inner_sig)?;
            Ok(DbusValue::Variant(Box::new(inner)))
        }
        b'a' => {
            *pos = align_up(*pos, 4);
            let byte_len = read_u32(buf, pos)? as usize;
            let elem_sig = &sig[1..];
            *pos = align_up(*pos, sig_alignment(elem_sig));
            let end = *pos + byte_len;
            if end > buf.len() {
                return Err(DbusError::Protocol("array exceeds buffer".to_string()));
            }
            let mut items = Vec::new();
            while *pos < end {
                items.push(decode_type(buf, pos, elem_sig)?);
            }
            Ok(DbusValue::Array {
                elem_sig: elem_sig.to_string(),
                items,
            })
        }
        b'(' => {
            *pos = align_up(*pos, 8);
            let inner = &sig[1..sig.len() - 1];
            let mut fields = Vec::new();
            let mut rest = inner;
            while !rest.is_empty() {
                let (one, next) = split_first_signature(rest)?;
                fields.push(decode_type(buf, pos, one)?);
                rest = next;
            }
            Ok(DbusValue::Struct(fields))
        }
        b'{' => {
            *pos = align_up(*pos, 8);
            let inner = &sig[1..sig.len() - 1];
            let (k_sig, v_sig) = split_first_signature(inner)?;
            let k = decode_type(buf, pos, k_sig)?;
            let v = decode_type(buf, pos, v_sig)?;
            Ok(DbusValue::DictEntry(Box::new(k), Box::new(v)))
        }
        other => Err(DbusError::Protocol(format!(
            "unsupported D-Bus signature byte '{}'",
            other as char
        ))),
    }
}

fn read_u32(buf: &[u8], pos: &mut usize) -> Result<u32, DbusError> {
    let slice: [u8; 4] = buf
        .get(*pos..*pos + 4)
        .ok_or_else(|| DbusError::Protocol("EOF reading u32".to_string()))?
        .try_into()
        .unwrap();
    *pos += 4;
    Ok(u32::from_le_bytes(slice))
}

fn split_first_signature(sig: &str) -> Result<(&str, &str), DbusError> {
    let bytes = sig.as_bytes();
    if bytes.is_empty() {
        return Err(DbusError::Protocol("empty signature".to_string()));
    }
    let mut idx = 0usize;
    while idx < bytes.len() && bytes[idx] == b'a' {
        idx += 1;
    }
    if idx >= bytes.len() {
        return Err(DbusError::Protocol(format!("malformed signature '{sig}'")));
    }
    let end = match bytes[idx] {
        b'(' => find_matching_delim(bytes, idx, b'(', b')')? + 1,
        b'{' => find_matching_delim(bytes, idx, b'{', b'}')? + 1,
        _ => idx + 1,
    };
    Ok((&sig[..end], &sig[end..]))
}

fn find_matching_delim(
    bytes: &[u8],
    start: usize,
    open: u8,
    close: u8,
) -> Result<usize, DbusError> {
    let mut depth = 0usize;
    for (i, &b) in bytes.iter().enumerate().skip(start) {
        if b == open {
            depth += 1;
        } else if b == close {
            depth -= 1;
            if depth == 0 {
                return Ok(i);
            }
        }
    }
    Err(DbusError::Protocol(
        "unmatched container in signature".to_string(),
    ))
}
