use super::*;

pub(super) const MAX_ADMIN_SESSIONS: usize = 256;

pub(super) async fn insert_admin_session(
    state: &AppState,
    session_token: String,
    expires_at: chrono::DateTime<Utc>,
) {
    let now = Utc::now();
    let mut sessions = state.admin_sessions.write().await;
    sessions.retain(|_, exp| *exp > now);
    while sessions.len() >= MAX_ADMIN_SESSIONS {
        if let Some(oldest_key) = sessions
            .iter()
            .min_by_key(|(_, exp)| *exp)
            .map(|(k, _)| k.clone())
        {
            sessions.remove(&oldest_key);
        } else {
            break;
        }
    }
    sessions.insert(session_token, expires_at);
}

pub(super) async fn admin_logout(
    State(state): State<Arc<AppState>>,
    headers: http::HeaderMap,
) -> impl IntoResponse {
    let token = headers
        .get("x-admin-token")
        .and_then(|v| v.to_str().ok())
        .or_else(|| {
            headers
                .get(http::header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("Admin "))
        });
    if let Some(t) = token {
        state.admin_sessions.write().await.remove(t);
    }
    Json(json!({ "ok": true }))
}

pub(super) async fn validate_admin_session(state: &AppState, token: &str) -> bool {
    let now = Utc::now();
    let sessions = state.admin_sessions.read().await;
    sessions.get(token).map(|exp| *exp > now).unwrap_or(false)
}

/// Verify Origin header on mutating Admin API requests (`POST`/`PUT`/`PATCH`/`DELETE`)
/// to defend against cross-site local port probing & CSRF.
/// - Requests without an `Origin` header (CLI tools like curl / remote-push) are allowed
///   because `x-admin-token` authentication is already enforced.
/// - When `Origin` is present, its host must match `X-Forwarded-Host` / `Host`, or both
///   origin and target host must be local loopback (`localhost`, `127.0.0.1`, `::1`).
pub(crate) fn validate_admin_write_origin_headers(
    method: &http::Method,
    origin_hdr: Option<&str>,
    host_hdr: Option<&str>,
) -> Result<(), &'static str> {
    if matches!(
        *method,
        http::Method::GET | http::Method::HEAD | http::Method::OPTIONS
    ) {
        return Ok(());
    }
    let Some(origin_raw) = origin_hdr.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    let origin_url = url::Url::parse(origin_raw).map_err(|_| "invalid Origin header")?;
    let origin_host = origin_url
        .host_str()
        .map(|h| h.to_ascii_lowercase())
        .ok_or("Origin missing host")?;

    let is_loopback = |h: &str| matches!(h, "localhost" | "127.0.0.1" | "::1" | "[::1]");
    let req_host_only = host_hdr
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|raw| {
            let first = raw.split(',').next().unwrap_or(raw).trim();
            if first.starts_with('[') {
                first
                    .split(']')
                    .next()
                    .map(|s| format!("{}]", s).to_ascii_lowercase())
                    .unwrap_or_else(|| first.to_ascii_lowercase())
            } else {
                first
                    .split(':')
                    .next()
                    .unwrap_or(first)
                    .to_ascii_lowercase()
            }
        });

    if let Some(target_host) = req_host_only {
        if origin_host == target_host || (is_loopback(&origin_host) && is_loopback(&target_host)) {
            return Ok(());
        }
        return Err("CSRF Origin mismatch on mutating admin endpoint");
    }

    if is_loopback(&origin_host) {
        return Ok(());
    }
    Err("CSRF Origin rejected on mutating admin endpoint")
}

pub(super) async fn admin_origin_guard_middleware(req: Request, next: Next) -> Response {
    let origin_hdr = req
        .headers()
        .get(http::header::ORIGIN)
        .and_then(|v| v.to_str().ok());
    let peer_ip = req
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0.ip().to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let trusted_host = crate::security::extract_trusted_request_host(req.headers(), &peer_ip);
    let host_hdr = (!trusted_host.is_empty()).then_some(trusted_host.as_str());

    if let Err(reason) = validate_admin_write_origin_headers(req.method(), origin_hdr, host_hdr) {
        return (StatusCode::FORBIDDEN, Json(json!({ "error": reason }))).into_response();
    }
    let mut res = next.run(req).await;
    if !res.headers().contains_key(http::header::CACHE_CONTROL) {
        res.headers_mut().insert(
            http::header::CACHE_CONTROL,
            http::HeaderValue::from_static("no-store"),
        );
    }
    res
}

pub(super) async fn admin_auth_middleware(
    State(state): State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    let token = req
        .headers()
        .get("x-admin-token")
        .and_then(|v| v.to_str().ok())
        .or_else(|| {
            req.headers()
                .get(http::header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("Admin "))
        });

    match token {
        Some(t) if validate_admin_session(&state, t).await => next.run(req).await,
        _ => (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "admin authentication required" })),
        )
            .into_response(),
    }
}

pub(super) async fn admin_auth_status(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let cfg = state.config.read().await;
    Json(json!({
        "initialized": !cfg.admin.password_hash.trim().is_empty(),
        "username": cfg.admin.username,
        "version": env!("CARGO_PKG_VERSION")
    }))
}

#[derive(Deserialize)]
pub(super) struct InitialSetupReq {
    username: String,
    password: String,
}

pub(super) async fn admin_initial_setup(
    State(state): State<Arc<AppState>>,
    Json(req): Json<InitialSetupReq>,
) -> impl IntoResponse {
    let username = req.username.trim().to_string();
    if username.is_empty() || username.len() > 64 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "管理员账号长度需为 1-64 个字符" })),
        )
            .into_response();
    }
    if req.password.len() < 6 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "密码长度至少需要 6 位" })),
        )
            .into_response();
    }

    {
        let cfg = state.config.read().await;
        if !cfg.admin.password_hash.trim().is_empty() {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "管理员账号已初始化，请使用登录接口" })),
            )
                .into_response();
        }
    }
    let hashed = crate::crypto::hash_password_async(req.password.clone()).await;
    let ttl_hours = {
        let mut cfg = state.config.write().await;
        if !cfg.admin.password_hash.trim().is_empty() {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "管理员账号已初始化，请使用登录接口" })),
            )
                .into_response();
        }
        cfg.admin.username = username.clone();
        cfg.admin.password_hash = hashed;
        cfg.admin.session_ttl_hours
    };

    if let Err(e) = state.persist_config().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }

    let session_token = generate_secret("adm_", 24);
    let now = Utc::now();
    let expires_at = now + Duration::hours(ttl_hours as i64);
    insert_admin_session(&state, session_token.clone(), expires_at).await;

    (
        StatusCode::OK,
        Json(json!({
            "token": session_token,
            "username": username,
            "expires_at": expires_at.to_rfc3339()
        })),
    )
        .into_response()
}

#[derive(Deserialize)]
pub(super) struct LoginReq {
    #[serde(default)]
    username: Option<String>,
    password: String,
    #[serde(default)]
    totp_code: Option<String>,
}

pub(super) async fn admin_login(
    State(state): State<Arc<AppState>>,
    extensions: http::Extensions,
    headers: http::HeaderMap,
    Json(req): Json<LoginReq>,
) -> impl IntoResponse {
    let peer_ip = extensions
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0.ip().to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let client_ip = crate::security::extract_client_ip(&headers, &peer_ip);
    if let Err(retry_secs) = state.rate_limiter.check_login_allowed(&client_ip) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({
                "error": format!("登录失败次数过多，IP 已被临时锁定，请 {} 秒后重试", retry_secs),
                "retry_after_secs": retry_secs
            })),
        )
            .into_response();
    }

    let (expected_user, expected_hash, ttl_hours, totp_enabled, totp_secret_enc) = {
        let cfg = state.config.read().await;
        (
            cfg.admin.username.clone(),
            cfg.admin.password_hash.clone(),
            cfg.admin.session_ttl_hours,
            cfg.admin.totp_enabled,
            cfg.admin.totp_secret.clone(),
        )
    };
    if expected_hash.trim().is_empty() {
        return (
            StatusCode::CONFLICT,
            Json(json!({ "error": "首次启动尚未设置管理员密码，请先完成初始化向导" })),
        )
            .into_response();
    }
    let username_ok = match req
        .username
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(u) => crate::crypto::ct_eq(u.as_bytes(), expected_user.as_bytes()),
        None => true,
    };
    let (pw_ok, needs_upgrade) =
        crate::crypto::verify_password_async(req.password.clone(), expected_hash.clone()).await;
    if !username_ok || !pw_ok {
        let locked = state.rate_limiter.record_login_failure(&client_ip);
        let msg = if let Some(secs) = locked {
            format!("密码错误次数过多，已锁定 {} 秒", secs)
        } else {
            "invalid admin username or password".to_string()
        };
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": msg }))).into_response();
    }

    if totp_enabled {
        let secret = totp_secret_enc
            .as_deref()
            .map(|s| crate::crypto::decrypt_secret(&state.config_path, s))
            .unwrap_or_default();
        if secret.is_empty() {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({
                    "error": "TOTP 密钥解密失败（.master.key 缺失或已损坏），请执行 mcp-server-box reset-password 恢复"
                })),
            )
                .into_response();
        }
        let code = req.totp_code.as_deref().unwrap_or("").trim();
        if code.is_empty() {
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({
                    "error": "需要输入 6 位 TOTP 双因素验证码",
                    "totp_required": true
                })),
            )
                .into_response();
        }
        match crate::crypto::verify_totp_step(&secret, code) {
            Some(step) if state.rate_limiter.consume_totp_step(step) => {}
            Some(_) => {
                state.rate_limiter.record_login_failure(&client_ip);
                return (
                    StatusCode::UNAUTHORIZED,
                    Json(json!({
                        "error": "该 TOTP 动态码已被使用，请等待下一组 6 位验证码",
                        "totp_required": true
                    })),
                )
                    .into_response();
            }
            None => {
                state.rate_limiter.record_login_failure(&client_ip);
                return (
                    StatusCode::UNAUTHORIZED,
                    Json(json!({
                        "error": "TOTP 验证码错误或已过期",
                        "totp_required": true
                    })),
                )
                    .into_response();
            }
        }
    }

    state.rate_limiter.record_login_success(&client_ip);

    // Transparently upgrade legacy bare SHA-256 password hash to PBKDF2-HMAC-SHA256
    if needs_upgrade {
        let upgraded = crate::crypto::hash_password_async(req.password.clone()).await;
        {
            let mut cfg = state.config.write().await;
            cfg.admin.password_hash = upgraded;
        }
        let _ = state.persist_config().await;
    }

    let session_token = generate_secret("adm_", 24);
    let now = Utc::now();
    let expires_at = now + Duration::hours(ttl_hours as i64);
    insert_admin_session(&state, session_token.clone(), expires_at).await;

    (
        StatusCode::OK,
        Json(json!({
            "token": session_token,
            "username": expected_user,
            "expires_at": expires_at.to_rfc3339()
        })),
    )
        .into_response()
}

#[derive(Deserialize)]
pub(super) struct WsQuery {
    token: Option<String>,
}

pub(super) async fn admin_ws_handler(
    State(state): State<Arc<AppState>>,
    extensions: http::Extensions,
    headers: http::HeaderMap,
    Query(q): Query<WsQuery>,
    ws: WebSocketUpgrade,
) -> Response {
    let origin_hdr = headers
        .get(http::header::ORIGIN)
        .and_then(|v| v.to_str().ok());
    let peer_ip = extensions
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0.ip().to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let trusted_host = crate::security::extract_trusted_request_host(&headers, &peer_ip);
    let host_hdr = (!trusted_host.is_empty()).then_some(trusted_host.as_str());
    if let Err(reason) =
        validate_admin_write_origin_headers(&http::Method::POST, origin_hdr, host_hdr)
    {
        return (StatusCode::FORBIDDEN, reason).into_response();
    }
    let token = match q.token.as_deref() {
        Some(t) if validate_admin_session(&state, t).await => t.to_string(),
        _ => return (StatusCode::UNAUTHORIZED, "unauthorized").into_response(),
    };
    ws.on_upgrade(move |socket| handle_ws(socket, state, token))
}

pub(super) async fn handle_ws(mut socket: WebSocket, state: Arc<AppState>, session_token: String) {
    let mut rx = state.audit_tx.subscribe();
    let mut auth_check = tokio::time::interval(std::time::Duration::from_secs(30));
    auth_check.tick().await;
    loop {
        tokio::select! {
            _ = auth_check.tick() => {
                if !validate_admin_session(&state, &session_token).await {
                    let _ = socket.send(Message::Close(None)).await;
                    break;
                }
            }
            res = rx.recv() => {
                match res {
                    Ok(rec) => {
                        if !validate_admin_session(&state, &session_token).await {
                            let _ = socket.send(Message::Close(None)).await;
                            break;
                        }
                        if let Ok(text) = serde_json::to_string(&rec) {
                            if socket.send(Message::Text(text.into())).await.is_err() {
                                break;
                            }
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            msg = socket.recv() => {
                match msg {
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
        }
    }
}
