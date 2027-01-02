use crate::state::AppState;
use anyhow::{anyhow, bail, Result};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use chrono::{DateTime, Utc};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot, RwLock};

#[derive(Debug, Clone, Serialize)]
pub struct ConnectedNodeInfo {
    pub node_name: String,
    pub os: String,
    pub arch: String,
    pub version: String,
    pub connected_at: String,
    pub last_seen_at: String,
    pub last_rtt_ms: Option<u64>,
    pub online: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum NodeFrame {
    Hello {
        node_name: String,
        os: String,
        arch: String,
        version: String,
    },
    Ping {
        ping_id: String,
    },
    Pong {
        ping_id: String,
    },
    ToolCall {
        call_id: String,
        tool: String,
        args: Value,
    },
    ToolResult {
        call_id: String,
        ok: bool,
        result: Value,
        #[serde(default)]
        error: Option<String>,
    },
    Shutdown {
        reason: String,
    },
}

struct NodeConnection {
    node_name: String,
    os: String,
    arch: String,
    version: String,
    connected_at: DateTime<Utc>,
    last_seen_at: Mutex<DateTime<Utc>>,
    last_rtt_ms: Mutex<Option<u64>>,
    tx: mpsc::UnboundedSender<Message>,
}

pub struct NodeHub {
    nodes: RwLock<HashMap<String, Arc<NodeConnection>>>,
    pending_calls: Mutex<HashMap<String, oneshot::Sender<Result<Value>>>>,
    pending_pings: Mutex<HashMap<String, (Instant, oneshot::Sender<u64>)>>,
}

impl NodeHub {
    pub fn new() -> Self {
        Self {
            nodes: RwLock::new(HashMap::new()),
            pending_calls: Mutex::new(HashMap::new()),
            pending_pings: Mutex::new(HashMap::new()),
        }
    }

    pub async fn list_nodes(&self) -> Vec<ConnectedNodeInfo> {
        let map = self.nodes.read().await;
        let mut out: Vec<ConnectedNodeInfo> = map
            .values()
            .map(|n| ConnectedNodeInfo {
                node_name: n.node_name.clone(),
                os: n.os.clone(),
                arch: n.arch.clone(),
                version: n.version.clone(),
                connected_at: n.connected_at.to_rfc3339(),
                last_seen_at: n
                    .last_seen_at
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .to_rfc3339(),
                last_rtt_ms: *n.last_rtt_ms.lock().unwrap_or_else(|e| e.into_inner()),
                online: true,
            })
            .collect();
        out.sort_by(|a, b| a.node_name.cmp(&b.node_name));
        out
    }

    pub async fn ping_node(&self, node_name: &str, timeout_secs: u64) -> Result<u64> {
        let node = self
            .nodes
            .read()
            .await
            .get(node_name)
            .cloned()
            .ok_or_else(|| anyhow!("device '{}' is not online", node_name))?;

        let ping_id = format!("ping_{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
        let (tx, rx) = oneshot::channel();
        self.pending_pings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(ping_id.clone(), (Instant::now(), tx));

        let frame = match serde_json::to_string(&NodeFrame::Ping {
            ping_id: ping_id.clone(),
        }) {
            Ok(f) => f,
            Err(e) => {
                self.pending_pings
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&ping_id);
                return Err(e.into());
            }
        };
        if node.tx.send(Message::Text(frame.into())).is_err() {
            self.pending_pings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&ping_id);
            bail!("failed to send ping to device '{}'", node_name);
        }

        let rtt = match tokio::time::timeout(Duration::from_secs(timeout_secs.max(1)), rx).await {
            Ok(Ok(ms)) => ms,
            _ => {
                self.pending_pings
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&ping_id);
                bail!("ping to device '{}' timed out", node_name);
            }
        };
        *node.last_rtt_ms.lock().unwrap_or_else(|e| e.into_inner()) = Some(rtt);
        *node.last_seen_at.lock().unwrap_or_else(|e| e.into_inner()) = Utc::now();
        Ok(rtt)
    }

    pub async fn shutdown_node(&self, node_name: &str, reason: &str) -> Result<bool> {
        let removed = self.nodes.write().await.remove(node_name);
        if let Some(node) = removed {
            let frame = serde_json::to_string(&NodeFrame::Shutdown {
                reason: reason.to_string(),
            })?;
            let _ = node.tx.send(Message::Text(frame.into()));
            let _ = node.tx.send(Message::Close(None));
            Ok(true)
        } else {
            Ok(false)
        }
    }

    pub async fn disconnect_all(&self) -> usize {
        let mut map = self.nodes.write().await;
        let count = map.len();
        for node in map.values() {
            if let Ok(frame) = serde_json::to_string(&NodeFrame::Shutdown {
                reason: "Hub administrator revoked all active sessions".to_string(),
            }) {
                let _ = node.tx.send(Message::Text(frame.into()));
            }
            let _ = node.tx.send(Message::Close(None));
        }
        map.clear();
        let mut pending = self.pending_calls.lock().unwrap_or_else(|e| e.into_inner());
        for (_, tx) in pending.drain() {
            let _ = tx.send(Err(anyhow!("Node disconnected due to session revocation")));
        }
        self.pending_pings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        count
    }

    pub async fn call_remote_tool(
        &self,
        node_name: &str,
        tool: &str,
        args: Value,
        timeout_secs: u64,
    ) -> Result<Value> {
        let node = self
            .nodes
            .read()
            .await
            .get(node_name)
            .cloned()
            .ok_or_else(|| anyhow!("target_device '{}' is not connected", node_name))?;

        let call_id = format!("rcall_{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
        let (tx, rx) = oneshot::channel();
        self.pending_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(call_id.clone(), tx);

        let frame = match serde_json::to_string(&NodeFrame::ToolCall {
            call_id: call_id.clone(),
            tool: tool.to_string(),
            args,
        }) {
            Ok(f) => f,
            Err(e) => {
                self.pending_calls
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&call_id);
                return Err(e.into());
            }
        };
        if node.tx.send(Message::Text(frame.into())).is_err() {
            self.pending_calls
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&call_id);
            bail!("failed to dispatch tool call to '{}'", node_name);
        }

        match tokio::time::timeout(Duration::from_secs(timeout_secs.clamp(5, 180)), rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => bail!(
                "device '{}' disconnected before returning tool result",
                node_name
            ),
            Err(_) => {
                self.pending_calls
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&call_id);
                bail!("remote tool '{}' on '{}' timed out", tool, node_name);
            }
        }
    }

    fn resolve_pong(&self, ping_id: &str) {
        if let Some((started, tx)) = self
            .pending_pings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(ping_id)
        {
            let ms = started.elapsed().as_millis() as u64;
            let _ = tx.send(ms);
        }
    }

    fn resolve_tool_result(&self, call_id: &str, ok: bool, result: Value, error: Option<String>) {
        if let Some(tx) = self
            .pending_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(call_id)
        {
            if ok {
                let _ = tx.send(Ok(result));
            } else {
                let _ = tx.send(Err(anyhow!(
                    "{}",
                    error.unwrap_or_else(|| "remote tool failed".to_string())
                )));
            }
        }
    }
}

pub async fn node_ws_handler(
    State(state): State<Arc<AppState>>,
    extensions: http::Extensions,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> impl IntoResponse {
    let peer_ip = extensions
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0.ip().to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let client_ip = crate::security::extract_client_ip(&headers, &peer_ip);

    if let Err(retry_secs) = state
        .rate_limiter
        .check_token_rpm(&format!("ws_node:{}", client_ip), 30)
    {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            axum::Json(
                json!({ "error": format!("rate limit exceeded; retry after {}s", retry_secs) }),
            ),
        )
            .into_response();
    }

    // Authenticate Bearer token using existing MCP token verification
    let auth_hdr = headers
        .get(http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let raw_token = auth_hdr
        .strip_prefix("Bearer ")
        .or_else(|| auth_hdr.strip_prefix("bearer "))
        .map(str::trim)
        .unwrap_or("");
    if raw_token.is_empty() {
        return (
            StatusCode::UNAUTHORIZED,
            axum::Json(json!({ "error": "missing Bearer token" })),
        )
            .into_response();
    }

    let cfg = state.config.read().await;
    if cfg.security.kill_switch {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            axum::Json(json!({ "error": "kill switch is active" })),
        )
            .into_response();
    }
    let authed = crate::security::verify_mcp_bearer(&cfg, Some(raw_token), &client_ip);
    drop(cfg);

    let Ok(client) = authed else {
        return (
            StatusCode::UNAUTHORIZED,
            axum::Json(json!({ "error": "invalid or revoked token" })),
        )
            .into_response();
    };
    // Restrict /ws/node registration to device tokens or elevated (non-low) policies
    if !client.token_name.starts_with("device:") && client.policy_id == "low" {
        return (
            StatusCode::FORBIDDEN,
            axum::Json(json!({ "error": "read-only 'low' tokens cannot register remote nodes" })),
        )
            .into_response();
    }
    let fallback_name = client.token_name.clone();

    ws.on_upgrade(move |socket| handle_node_socket(state, socket, fallback_name))
        .into_response()
}

async fn handle_node_socket(state: Arc<AppState>, socket: WebSocket, fallback_name: String) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<Message>();

    let writer = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if ws_tx.send(msg).await.is_err() {
                break;
            }
        }
    });

    let mut registered_name: Option<String> = None;
    let mut registered_conn: Option<Arc<NodeConnection>> = None;

    while let Some(Ok(msg)) = ws_rx.next().await {
        match msg {
            Message::Text(text) => {
                let Ok(frame) = serde_json::from_str::<NodeFrame>(&text) else {
                    continue;
                };
                match frame {
                    NodeFrame::Hello {
                        node_name,
                        os,
                        arch,
                        version,
                    } => {
                        // Bind device:* tokens strictly to their paired device name; reject hijacking an active node.
                        let name = if let Some(bound) = fallback_name.strip_prefix("device:") {
                            bound.trim().to_string()
                        } else if node_name.trim().is_empty() {
                            fallback_name.clone()
                        } else {
                            node_name.trim().to_string()
                        };
                        let mut nodes_guard = state.node_hub.nodes.write().await;
                        if nodes_guard.len() >= 128 && !nodes_guard.contains_key(&name) {
                            tracing::warn!(
                                "NodeHub max connected nodes (128) reached; rejecting '{}'",
                                name
                            );
                            break;
                        }
                        if nodes_guard.contains_key(&name)
                            && registered_name.as_deref() != Some(name.as_str())
                        {
                            tracing::warn!(
                                "Rejecting duplicate node_name '{}' hijack attempt",
                                name
                            );
                            break;
                        }
                        let conn = Arc::new(NodeConnection {
                            node_name: name.clone(),
                            os,
                            arch,
                            version,
                            connected_at: Utc::now(),
                            last_seen_at: Mutex::new(Utc::now()),
                            last_rtt_ms: Mutex::new(None),
                            tx: tx.clone(),
                        });
                        nodes_guard.insert(name.clone(), Arc::clone(&conn));
                        drop(nodes_guard);
                        registered_name = Some(name.clone());
                        registered_conn = Some(conn);
                        tracing::info!("Remote node connected: {}", name);
                    }
                    NodeFrame::Pong { ping_id } => {
                        state.node_hub.resolve_pong(&ping_id);
                    }
                    NodeFrame::ToolResult {
                        call_id,
                        ok,
                        result,
                        error,
                    } => {
                        if let Some(ref name) = registered_name {
                            if let Some(n) = state.node_hub.nodes.read().await.get(name) {
                                *n.last_seen_at.lock().unwrap_or_else(|e| e.into_inner()) =
                                    Utc::now();
                            }
                        }
                        state
                            .node_hub
                            .resolve_tool_result(&call_id, ok, result, error);
                    }
                    _ => {}
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }

    if let (Some(name), Some(my_conn)) = (registered_name, registered_conn) {
        let mut nodes = state.node_hub.nodes.write().await;
        if nodes
            .get(&name)
            .map(|c| Arc::ptr_eq(c, &my_conn))
            .unwrap_or(false)
        {
            nodes.remove(&name);
            tracing::info!("Remote node disconnected: {}", name);
        }
    }
    writer.abort();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn node_hub_registers_pings_and_disconnects() {
        let hub = NodeHub::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        hub.nodes.write().await.insert(
            "office-pc".to_string(),
            Arc::new(NodeConnection {
                node_name: "office-pc".to_string(),
                os: "windows".to_string(),
                arch: "x86_64".to_string(),
                version: "0.33.0".to_string(),
                connected_at: Utc::now(),
                last_seen_at: Mutex::new(Utc::now()),
                last_rtt_ms: Mutex::new(None),
                tx,
            }),
        );

        let list = hub.list_nodes().await;
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].node_name, "office-pc");

        // Spawn simulated pong responder
        let hub_ref = Arc::new(hub);
        let h2 = Arc::clone(&hub_ref);
        tokio::spawn(async move {
            if let Some(Message::Text(raw)) = rx.recv().await {
                if let Ok(NodeFrame::Ping { ping_id }) = serde_json::from_str(&raw) {
                    h2.resolve_pong(&ping_id);
                }
            }
        });
        let rtt = hub_ref.ping_node("office-pc", 3).await.unwrap();
        assert!(rtt < 3000);

        let disconnected = hub_ref.disconnect_all().await;
        assert_eq!(disconnected, 1);
        assert!(hub_ref.list_nodes().await.is_empty());
    }
}
