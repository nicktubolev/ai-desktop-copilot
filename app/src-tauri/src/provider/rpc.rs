//! Newline-delimited JSON-RPC over a child's stdio, as spoken by `codex app-server` (no `jsonrpc` field).
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
};

use serde_json::{json, Value};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt},
    sync::{broadcast, oneshot, Mutex},
};

#[derive(Debug, Clone)]
pub struct Notification {
    pub method: String,
    pub params: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RpcError {
    /// The server answered with an error object.
    Server(String),
    /// The connection closed before an answer arrived; the server may or may not have acted on the request.
    Closed,
}

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, RpcError>>>>>;
type Writer = Arc<Mutex<Box<dyn AsyncWrite + Send + Unpin>>>;

pub struct RpcClient {
    writer: Writer,
    pending: Pending,
    next_id: AtomicU64,
    notifications: broadcast::Sender<Notification>,
    open: Arc<AtomicBool>,
}

impl RpcClient {
    pub fn new(reader: impl AsyncBufRead + Send + Unpin + 'static, writer: impl AsyncWrite + Send + Unpin + 'static) -> Self {
        let writer: Writer = Arc::new(Mutex::new(Box::new(writer)));
        let pending: Pending = Arc::default();
        let (notifications, _) = broadcast::channel(1024);
        let open = Arc::new(AtomicBool::new(true));
        tokio::spawn(read_loop(reader, writer.clone(), pending.clone(), notifications.clone(), open.clone()));
        Self { writer, pending, next_id: AtomicU64::new(1), notifications, open }
    }

    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Notification> {
        self.notifications.subscribe()
    }

    pub async fn request(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);
        let sent = write_line(&self.writer, &json!({ "id": id, "method": method, "params": params })).await;
        if !sent {
            self.pending.lock().await.remove(&id);
            return Err(RpcError::Closed);
        }
        rx.await.unwrap_or(Err(RpcError::Closed))
    }

    pub async fn notify(&self, method: &str) -> bool {
        write_line(&self.writer, &json!({ "method": method })).await
    }
}

async fn write_line(writer: &Writer, message: &Value) -> bool {
    let mut line = message.to_string();
    line.push('\n');
    let mut writer = writer.lock().await;
    writer.write_all(line.as_bytes()).await.is_ok() && writer.flush().await.is_ok()
}

async fn read_loop(
    reader: impl AsyncBufRead + Unpin,
    writer: Writer,
    pending: Pending,
    notifications: broadcast::Sender<Notification>,
    open: Arc<AtomicBool>,
) {
    let mut lines = reader.lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
        let id = message.get("id").cloned();
        let method = message.get("method").and_then(Value::as_str).map(str::to_owned);
        match (id, method) {
            (Some(id), Some(method)) => {
                // Server-initiated requests ask for approvals, tool calls or credentials; the copilot grants none.
                let reply = json!({ "id": id, "error": { "code": -32000, "message": format!("{method} is not permitted by this client") } });
                write_line(&writer, &reply).await;
            }
            (Some(id), None) => {
                let Some(id) = id.as_u64() else { continue };
                let Some(tx) = pending.lock().await.remove(&id) else { continue };
                let result = match message.get("error") {
                    Some(error) => Err(RpcError::Server(
                        error.get("message").and_then(Value::as_str).unwrap_or("unknown error").to_owned(),
                    )),
                    None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
                };
                let _ = tx.send(result);
            }
            (None, Some(method)) => {
                let params = message.get("params").cloned().unwrap_or(Value::Null);
                let _ = notifications.send(Notification { method, params });
            }
            (None, None) => {}
        }
    }
    open.store(false, Ordering::SeqCst);
    for (_, tx) in pending.lock().await.drain() {
        let _ = tx.send(Err(RpcError::Closed));
    }
    let _ = notifications.send(Notification { method: CLOSED.into(), params: Value::Null });
}

/// Synthetic notification emitted once when the server's output ends.
pub const CLOSED: &str = "copilot/closed";
