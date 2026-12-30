use anyhow::{anyhow, Result};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientManifestBundle {
    pub server_name: String,
    pub endpoint_url: String,
    pub transport: String,
    pub group: Option<String>,
    pub claude_code_cli: String,
    pub claude_code_json: String,
    pub cursor_deeplink: String,
    pub cursor_json: String,
    pub vscode_json: String,
    pub gemini_extension: String,
    pub mcp_registry: String,
    pub claude_desktop_stdio_json: String,
    pub url_token_endpoint: Option<String>,
    pub basic_auth_hint: Option<String>,
    pub web_connector_guide: String,
}

fn normalize_server_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        "mcp-server-box".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn resolve_endpoint_url(
    base_url: &str,
    group: Option<&str>,
    transport: &str,
) -> Result<String> {
    let trimmed = base_url.trim().trim_end_matches('/');
    let parsed =
        url::Url::parse(trimmed).map_err(|e| anyhow!("endpoint_url 不是合法的 URL: {}", e))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(anyhow!(
            "endpoint_url 必须是以 http:// 或 https:// 开头的有效地址"
        ));
    }

    // Strip trailing /mcp, /mcp/g/<group>, /sse, /sse/g/<group> if caller already passed a full endpoint
    let path = parsed.path().trim_end_matches('/');
    let origin = format!(
        "{}://{}{}",
        parsed.scheme(),
        parsed.host_str().unwrap_or("127.0.0.1"),
        parsed.port().map(|p| format!(":{}", p)).unwrap_or_default()
    );
    let _ = path;

    let prefix = if transport.eq_ignore_ascii_case("sse") {
        "sse"
    } else {
        "mcp"
    };
    let clean_group = group.map(str::trim).filter(|g| !g.is_empty());
    let final_url = match clean_group {
        Some(g) => format!("{}/{}/g/{}", origin, prefix, g),
        None => format!("{}/{}", origin, prefix),
    };
    Ok(final_url)
}

pub fn build_client_manifests(
    server_name: &str,
    base_url: &str,
    group: Option<&str>,
    transport: &str,
    bearer_token: Option<&str>,
    version: &str,
) -> Result<ClientManifestBundle> {
    let name = normalize_server_name(server_name);
    let norm_transport = if transport.eq_ignore_ascii_case("sse") {
        "sse".to_string()
    } else {
        "http".to_string()
    };
    let endpoint_url = resolve_endpoint_url(base_url, group, &norm_transport)?;
    let token_clean = bearer_token.map(str::trim).filter(|t| !t.is_empty());

    let auth_headers = token_clean.map(|tok| {
        json!({
            "Authorization": format!("Bearer {}", tok)
        })
    });

    // 1. Claude Code CLI
    let claude_code_cli = match token_clean {
        Some(tok) => format!(
            "claude mcp add --transport {} {} {} --header \"Authorization: Bearer {}\"",
            norm_transport, name, endpoint_url, tok
        ),
        None => format!(
            "claude mcp add --transport {} {} {}",
            norm_transport, name, endpoint_url
        ),
    };

    // 2. Claude Code .mcp.json
    let mut claude_entry = json!({
        "type": norm_transport,
        "url": endpoint_url,
    });
    if let Some(ref hdrs) = auth_headers {
        claude_entry["headers"] = hdrs.clone();
    }
    let claude_code_json = serde_json::to_string_pretty(&json!({
        "mcpServers": {
            &name: claude_entry
        }
    }))?;

    // 3. Cursor ~/.cursor/mcp.json + cursor:// deeplink
    let mut cursor_entry = json!({
        "url": endpoint_url,
    });
    if let Some(ref hdrs) = auth_headers {
        cursor_entry["headers"] = hdrs.clone();
    }
    let cursor_json = serde_json::to_string_pretty(&json!({
        "mcpServers": {
            &name: cursor_entry
        }
    }))?;
    let cursor_cfg_b64 = STANDARD.encode(serde_json::to_string(&cursor_entry)?.as_bytes());
    let cursor_deeplink = format!(
        "cursor://anysphere.cursor-deeplink/mcp/install?name={}&config={}",
        url::form_urlencoded::byte_serialize(name.as_bytes()).collect::<String>(),
        url::form_urlencoded::byte_serialize(cursor_cfg_b64.as_bytes()).collect::<String>()
    );

    // 4. VS Code .vscode/mcp.json
    let mut vscode_entry = json!({
        "type": norm_transport,
        "url": endpoint_url,
    });
    if let Some(ref hdrs) = auth_headers {
        vscode_entry["headers"] = hdrs.clone();
    }
    let vscode_json = serde_json::to_string_pretty(&json!({
        "servers": {
            &name: vscode_entry
        }
    }))?;

    // 5. Gemini CLI gemini-extension.json
    let mut gemini_entry = json!({
        "httpUrl": endpoint_url,
    });
    if let Some(ref hdrs) = auth_headers {
        gemini_entry["headers"] = hdrs.clone();
    }
    let gemini_extension = serde_json::to_string_pretty(&json!({
        "name": name,
        "version": version,
        "description": "Self-hosted single-binary HTTP MCP server (mcp-server-box)",
        "mcpServers": {
            &name: gemini_entry
        }
    }))?;

    // 6. Official MCP Registry server.json
    let registry_transport = if norm_transport == "sse" {
        "sse"
    } else {
        "streamable-http"
    };
    let mcp_registry = serde_json::to_string_pretty(&json!({
        "$schema": "https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json",
        "name": format!("local/{}", name),
        "title": name,
        "description": "Self-hosted single-binary HTTP MCP server with workspace, terminal, and remote node tools.",
        "version": version,
        "remotes": [
            {
                "type": registry_transport,
                "url": endpoint_url
            }
        ]
    }))?;

    // 6.5. Claude Desktop (stdio-only client via built-in `mcp-server-box bridge`)
    let mut bridge_env = json!({
        "MCP_BOX_URL": endpoint_url
    });
    if let Some(tok) = token_clean {
        bridge_env["MCP_BOX_TOKEN"] = json!(tok);
    }
    let claude_desktop_stdio_json = serde_json::to_string_pretty(&json!({
        "mcpServers": {
            &name: {
                "command": "mcp-server-box",
                "args": ["bridge"],
                "env": bridge_env
            }
        }
    }))?;

    // 6.6. URL-Token & HTTP Basic Auth compatibility helpers (requires opt-in per token)
    let url_token_endpoint = token_clean.map(|tok| {
        format!(
            "{}?token={}",
            endpoint_url,
            url::form_urlencoded::byte_serialize(tok.as_bytes()).collect::<String>()
        )
    });
    let basic_auth_hint = token_clean.map(|tok| {
        format!(
            "Username: mcp (任意非空用户名) / Password: {} (需在对应令牌开启 Basic Auth 兼容)",
            tok
        )
    });

    // 7. Web AI Connector Guide (Gemini Web / ChatGPT / claude.ai + Local stdio)
    let mut web_connector_guide = format!(
        "1. 打开 Gemini Web (gemini.google.com/customize/connectors -> + Custom)、ChatGPT (设置 -> Apps & Connectors -> 开发者模式 -> 创建连接器) 或 claude.ai (Settings -> Connectors -> Add custom connector)。\n\
         2. 填写远程 MCP 服务地址：{}\n\
         3. 认证方式选择 OAuth 2.0/2.1（无需手动粘贴密钥，留空 Client ID/Secret 即可自动动态注册），点击连接后使用管理员密码完成授权。\n\n\
         [Google/Gemini 连接器避坑提醒]\n\
         - Google 按公网域名（hostname）绑定 OAuth 账号；请勿在同一域名下（即使更换端口）重复注册第二个测试连接器，否则会互相覆盖/踢掉已授权链接。如需并行测试，请使用独立域名。\n\n\
         [Gemini 桌面端 / 本地零隧道 stdio 模式]\n\
         - 无需公网隧道与 OAuth，在 Local MCP Command 中直接配置绝对路径：\n\
           mcp-server-box stdio --config <config.toml绝对路径> --policy full",
        endpoint_url
    );
    if let Some(ref utok_url) = url_token_endpoint {
        web_connector_guide.push_str(&format!(
            "\n\n[兼容模式 - 仅支持单 URL 的客户端]（需先在对应令牌开启 URL-Token 兼容）：\n{}",
            utok_url
        ));
    }

    Ok(ClientManifestBundle {
        server_name: name,
        endpoint_url,
        transport: norm_transport,
        group: group
            .map(str::trim)
            .filter(|g| !g.is_empty())
            .map(str::to_string),
        claude_code_cli,
        claude_code_json,
        cursor_deeplink,
        cursor_json,
        vscode_json,
        gemini_extension,
        mcp_registry,
        claude_desktop_stdio_json,
        url_token_endpoint,
        basic_auth_hint,
        web_connector_guide,
    })
}

pub fn build_manifest_zip_bytes(bundle: &ClientManifestBundle) -> Result<Vec<u8>> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        let opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        let files: [(&str, &str); 7] = [
            (".mcp.json", &bundle.claude_code_json),
            ("cursor-mcp.json", &bundle.cursor_json),
            ("vscode-mcp.json", &bundle.vscode_json),
            ("gemini-extension.json", &bundle.gemini_extension),
            ("server.json", &bundle.mcp_registry),
            (
                "claude-desktop-stdio.json",
                &bundle.claude_desktop_stdio_json,
            ),
            ("CONNECT-GUIDE.txt", &bundle.web_connector_guide),
        ];

        for (filename, content) in files {
            zip.start_file(filename, opts)?;
            zip.write_all(content.as_bytes())?;
        }
        zip.finish()?;
    }
    Ok(cursor.into_inner())
}

#[allow(dead_code)]
pub fn parse_json_check(raw: &str) -> Result<Value> {
    Ok(serde_json::from_str(raw)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn builds_valid_manifests_and_zip_bundle() {
        let bundle = build_client_manifests(
            "mcp-home",
            "https://home.example.com/mcp",
            Some("coding"),
            "http",
            Some("tok_secret_123"),
            "0.33.0",
        )
        .expect("bundle should build");

        assert_eq!(bundle.endpoint_url, "https://home.example.com/mcp/g/coding");
        assert!(bundle.claude_code_cli.contains(
            "claude mcp add --transport http mcp-home https://home.example.com/mcp/g/coding"
        ));
        assert!(bundle
            .cursor_deeplink
            .starts_with("cursor://anysphere.cursor-deeplink/mcp/install?"));

        // Verify every JSON manifest parses cleanly
        for raw in [
            &bundle.claude_code_json,
            &bundle.cursor_json,
            &bundle.vscode_json,
            &bundle.gemini_extension,
            &bundle.mcp_registry,
            &bundle.claude_desktop_stdio_json,
        ] {
            parse_json_check(raw).expect("manifest must be valid JSON");
        }

        // Verify ZIP bundle contains all 7 files
        let zip_bytes = build_manifest_zip_bytes(&bundle).expect("zip should build");
        let mut archive = zip::ZipArchive::new(Cursor::new(zip_bytes)).expect("valid zip");
        assert_eq!(archive.len(), 7);
        let mut s = String::new();
        archive
            .by_name("server.json")
            .expect("server.json present")
            .read_to_string(&mut s)
            .unwrap();
        assert!(s.contains("streamable-http"));
    }

    #[test]
    fn resolves_sse_and_strips_existing_suffix() {
        let url = resolve_endpoint_url("https://demo.example.com/mcp/g/old", None, "sse").unwrap();
        assert_eq!(url, "https://demo.example.com/sse");
        assert!(resolve_endpoint_url("ftp://bad.example.com", None, "http").is_err());
    }
}
