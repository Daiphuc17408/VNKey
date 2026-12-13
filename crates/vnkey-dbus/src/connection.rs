//! Async D-Bus session connection with SASL EXTERNAL auth, request/reply correlation,
//! incoming method call dispatch, and broadcast signal subscription.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use bytes::BytesMut;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::sync::{Mutex, broadcast, mpsc, oneshot};

use crate::error::DbusError;
use crate::wire::{DbusMessage, DbusValue, MessageType};

const DEFAULT_CALL_TIMEOUT: Duration = Duration::from_secs(5);

/// An authenticated, multiplexed D-Bus connection.
#[derive(Clone)]
pub struct DbusConnection {
    unique_name: String,
    serial: Arc<AtomicU32>,
    out_tx: mpsc::Sender<DbusMessage>,
    pending: Arc<Mutex<HashMap<u32, oneshot::Sender<DbusMessage>>>>,
    signals_tx: broadcast::Sender<DbusMessage>,
    calls_rx: Arc<Mutex<Option<mpsc::Receiver<DbusMessage>>>>,
}

impl DbusConnection {
    /// Connects to the session bus via `DBUS_SESSION_BUS_ADDRESS`.
    ///
    /// # Errors
    /// Returns [`DbusError`] if the env var is missing/invalid or auth fails.
    pub async fn connect_session() -> Result<Self, DbusError> {
        let addr = std::env::var("DBUS_SESSION_BUS_ADDRESS")
            .map_err(|_| DbusError::InvalidAddress("DBUS_SESSION_BUS_ADDRESS not set".into()))?;
        Self::connect_address(&addr).await
    }

    /// Connects to an explicit D-Bus address (e.g. `unix:path=/tmp/...` or `unix:abstract=...`).
    ///
    /// # Errors
    /// Returns [`DbusError`] if the address is unsupported or SASL/Hello fails.
    pub async fn connect_address(addr: &str) -> Result<Self, DbusError> {
        let mut stream = open_unix_bus(addr).await?;
        sasl_external_auth(&mut stream).await?;

        let (mut reader, mut writer) = stream.into_split();
        let (out_tx, mut out_rx) = mpsc::channel::<DbusMessage>(256);
        let (signals_tx, _) = broadcast::channel::<DbusMessage>(256);
        let (calls_tx, calls_rx) = mpsc::channel::<DbusMessage>(256);
        let pending: Arc<Mutex<HashMap<u32, oneshot::Sender<DbusMessage>>>> =
            Arc::new(Mutex::new(HashMap::new()));

        let pending_reader = Arc::clone(&pending);
        let signals_reader = signals_tx.clone();

        tokio::spawn(async move {
            while let Some(msg) = out_rx.recv().await {
                let bytes = msg.encode();
                if writer.write_all(&bytes).await.is_err() {
                    break;
                }
            }
        });

        tokio::spawn(async move {
            let mut buf = BytesMut::with_capacity(4096);
            loop {
                match reader.read_buf(&mut buf).await {
                    Ok(0) | Err(_) => {
                        let mut map = pending_reader.lock().await;
                        map.clear();
                        break;
                    }
                    Ok(_) => loop {
                        match DbusMessage::try_decode(&buf) {
                            Ok(Some((msg, consumed))) => {
                                let _ = buf.split_to(consumed);
                                match msg.msg_type {
                                    MessageType::MethodReturn | MessageType::Error => {
                                        if let Some(reply_serial) = msg.reply_serial {
                                            let tx = {
                                                let mut map = pending_reader.lock().await;
                                                map.remove(&reply_serial)
                                            };
                                            if let Some(tx) = tx {
                                                let _ = tx.send(msg);
                                            }
                                        }
                                    }
                                    MessageType::Signal => {
                                        let _ = signals_reader.send(msg);
                                    }
                                    MessageType::MethodCall => {
                                        let _ = calls_tx.send(msg).await;
                                    }
                                }
                            }
                            Ok(None) => break,
                            Err(err) => {
                                tracing::warn!("D-Bus decode error: {err}");
                                return;
                            }
                        }
                    },
                }
            }
        });

        let mut conn = Self {
            unique_name: String::new(),
            serial: Arc::new(AtomicU32::new(1)),
            out_tx,
            pending,
            signals_tx,
            calls_rx: Arc::new(Mutex::new(Some(calls_rx))),
        };

        let hello_reply = conn
            .call_method(
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "Hello",
                Vec::new(),
            )
            .await?;

        conn.unique_name = hello_reply
            .body
            .first()
            .and_then(DbusValue::as_str)
            .ok_or_else(|| DbusError::Protocol("Hello reply missing unique name".into()))?
            .to_string();

        Ok(conn)
    }

    /// Returns the bus-assigned unique name (e.g. `:1.42`).
    #[must_use]
    pub fn unique_name(&self) -> &str {
        &self.unique_name
    }

    /// Allocates a new non-zero D-Bus message serial.
    #[must_use]
    pub fn next_serial(&self) -> u32 {
        let s = self.serial.fetch_add(1, Ordering::Relaxed);
        if s == 0 {
            self.serial.fetch_add(1, Ordering::Relaxed)
        } else {
            s
        }
    }

    /// Subscribes to incoming D-Bus signals before calling methods like `GetState`.
    #[must_use]
    pub fn subscribe_signals(&self) -> broadcast::Receiver<DbusMessage> {
        self.signals_tx.subscribe()
    }

    /// Takes the receiver for incoming `METHOD_CALL` messages (used by server handlers).
    pub async fn take_incoming_calls(&self) -> Option<mpsc::Receiver<DbusMessage>> {
        self.calls_rx.lock().await.take()
    }

    /// Sends a raw D-Bus message (reply, error, or signal).
    ///
    /// # Errors
    /// Returns [`DbusError::Disconnected`] if the writer task exited.
    pub async fn send_message(&self, msg: DbusMessage) -> Result<(), DbusError> {
        self.out_tx
            .send(msg)
            .await
            .map_err(|_| DbusError::Disconnected)
    }

    /// Invokes a D-Bus method and awaits its reply or error.
    ///
    /// # Errors
    /// Returns [`DbusError::RemoteError`] if the remote returned a D-Bus error, or
    /// [`DbusError::Disconnected`] on timeout/EOF.
    pub async fn call_method(
        &self,
        destination: &str,
        path: &str,
        interface: &str,
        member: &str,
        body: Vec<DbusValue>,
    ) -> Result<DbusMessage, DbusError> {
        let serial = self.next_serial();
        let msg = DbusMessage::method_call(serial, destination, path, interface, member, body);
        let (tx, rx) = oneshot::channel();
        {
            let mut map = self.pending.lock().await;
            map.insert(serial, tx);
        }

        if self.out_tx.send(msg).await.is_err() {
            let mut map = self.pending.lock().await;
            map.remove(&serial);
            return Err(DbusError::Disconnected);
        }

        let reply = match tokio::time::timeout(DEFAULT_CALL_TIMEOUT, rx).await {
            Ok(Ok(m)) => m,
            Ok(Err(_)) | Err(_) => {
                let mut map = self.pending.lock().await;
                map.remove(&serial);
                return Err(DbusError::Disconnected);
            }
        };

        if reply.msg_type == MessageType::Error {
            let name = reply
                .error_name
                .unwrap_or_else(|| "org.freedesktop.DBus.Error.Failed".to_string());
            let message = reply
                .body
                .first()
                .and_then(DbusValue::as_str)
                .unwrap_or("")
                .to_string();
            return Err(DbusError::RemoteError { name, message });
        }

        Ok(reply)
    }

    /// Requests a well-known bus name (`DBUS_NAME_FLAG_REPLACE_EXISTING` / `DO_NOT_QUEUE`).
    ///
    /// # Errors
    /// Returns [`DbusError`] if the name cannot be acquired.
    pub async fn request_name(&self, name: &str) -> Result<u32, DbusError> {
        // flags: 0x2 (REPLACE_EXISTING) | 0x4 (DO_NOT_QUEUE) = 6
        let reply = self
            .call_method(
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "RequestName",
                vec![DbusValue::String(name.to_string()), DbusValue::Uint32(6)],
            )
            .await?;
        Ok(reply.body.first().and_then(DbusValue::as_u32).unwrap_or(0))
    }

    /// Adds a D-Bus match rule for signals.
    ///
    /// # Errors
    /// Returns [`DbusError`] if the bus rejects the rule.
    pub async fn add_match(&self, rule: &str) -> Result<(), DbusError> {
        let _ = self
            .call_method(
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "AddMatch",
                vec![DbusValue::String(rule.to_string())],
            )
            .await?;
        Ok(())
    }

    /// Queries the current owner of `name`, returning `Ok(None)` if unowned.
    ///
    /// # Errors
    /// Returns [`DbusError`] on transport errors.
    pub async fn get_name_owner(&self, name: &str) -> Result<Option<String>, DbusError> {
        match self
            .call_method(
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "GetNameOwner",
                vec![DbusValue::String(name.to_string())],
            )
            .await
        {
            Ok(reply) => Ok(reply
                .body
                .first()
                .and_then(DbusValue::as_str)
                .map(str::to_string)),
            Err(DbusError::RemoteError { name, .. })
                if name == "org.freedesktop.DBus.Error.NameHasNoOwner" =>
            {
                Ok(None)
            }
            Err(err) => Err(err),
        }
    }
}

async fn open_unix_bus(addr: &str) -> Result<UnixStream, DbusError> {
    let first = addr.split(';').next().unwrap_or(addr).trim();
    let rest = first
        .strip_prefix("unix:")
        .ok_or_else(|| DbusError::InvalidAddress(addr.to_string()))?;

    for part in rest.split(',') {
        if let Some(path) = part.strip_prefix("path=") {
            return UnixStream::connect(path).await.map_err(DbusError::Io);
        }
        if let Some(abs) = part.strip_prefix("abstract=") {
            let mut abstract_path = String::with_capacity(abs.len() + 1);
            abstract_path.push('\0');
            abstract_path.push_str(abs);
            return UnixStream::connect(abstract_path)
                .await
                .map_err(DbusError::Io);
        }
    }

    Err(DbusError::InvalidAddress(addr.to_string()))
}

async fn sasl_external_auth(stream: &mut UnixStream) -> Result<(), DbusError> {
    // D-Bus requires a single NUL byte before SASL commands.
    stream.write_all(&[0u8]).await?;

    let uid = unsafe { libc::geteuid() };
    let uid_str = uid.to_string();
    let mut hex_uid = String::with_capacity(uid_str.len() * 2);
    for b in uid_str.as_bytes() {
        use std::fmt::Write as _;
        let _ = write!(hex_uid, "{b:02x}");
    }

    let auth_cmd = format!("AUTH EXTERNAL {hex_uid}\r\n");
    stream.write_all(auth_cmd.as_bytes()).await?;

    let line = read_crlf_line(stream).await?;
    if !line.starts_with("OK ") {
        return Err(DbusError::AuthFailed(line));
    }

    stream.write_all(b"BEGIN\r\n").await?;
    Ok(())
}

async fn read_crlf_line(stream: &mut UnixStream) -> Result<String, DbusError> {
    let mut buf = Vec::with_capacity(64);
    let mut byte = [0u8; 1];
    loop {
        let n = stream.read(&mut byte).await?;
        if n == 0 {
            return Err(DbusError::AuthFailed("unexpected EOF during SASL".into()));
        }
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n") {
            let s = String::from_utf8(buf[..buf.len() - 2].to_vec())
                .map_err(|e| DbusError::AuthFailed(e.to_string()))?;
            return Ok(s);
        }
        if buf.len() > 1024 {
            return Err(DbusError::AuthFailed("SASL line too long".into()));
        }
    }
}
