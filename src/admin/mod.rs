use crate::config::{
    generate_secret, normalize_display_path, sha256_hex, DesktopPolicy, OAuthClientConfig,
    PolicyProfile, SecurityMode, TokenConfig, UpstreamMcpConfig, UpstreamPolicyMode,
    UpstreamPolicyRule, UpstreamTransport, WorkspaceConfig, WorkspacePermission,
};
use crate::state::AppState;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{DefaultBodyLimit, Path, Query, Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::Arc;

mod auth;
mod bots_patrol;
mod core;
mod gemini_bridge;
mod gemini_bridge_accounts;
mod gemini_bridge_ext;
mod magpie_chat;
mod nodes_diag;
mod ops_channels;
mod plugins_api;
mod security_tools;
mod settings;
mod upstreams_skills;
mod vision_previews;
mod workspaces_tasks;

use auth::*;
use bots_patrol::*;
use core::*;
use gemini_bridge::*;
use gemini_bridge_accounts::*;
use gemini_bridge_ext::*;
use magpie_chat::*;
use nodes_diag::*;
use ops_channels::*;
use plugins_api::*;
use security_tools::*;
use settings::*;
use upstreams_skills::*;
use vision_previews::*;
use workspaces_tasks::*;

pub fn admin_router(state: Arc<AppState>) -> Router {
    let public = Router::new()
        .route("/api/admin/auth-status", get(admin_auth_status))
        .route("/api/admin/setup", post(admin_initial_setup))
        .route("/api/admin/login", post(admin_login))
        .route(
            "/api/hooks/bots/{bot_id}/{token}",
            post(trigger_bot_webhook_api),
        )
        .route("/api/admin/ws", get(admin_ws_handler))
        .route(
            "/_magpie/plugin/{token}/_magpie/bridge.js",
            get(serve_plugin_bridge_js),
        )
        .route(
            "/_magpie/plugin/{token}/_panel/{idx}/_magpie/bridge.js",
            get(serve_plugin_panel_bridge_js),
        )
        .route(
            "/_magpie/plugin/{token}/_panel/{idx}/{*path}",
            get(serve_plugin_panel_asset),
        )
        .route(
            "/_magpie/plugin/{token}/{*path}",
            get(serve_plugin_page_asset),
        )
        .with_state(Arc::clone(&state));

    let protected = Router::new()
        .route("/api/admin/logout", post(admin_logout))
        .route("/api/admin/status", get(get_status))
        .route("/api/admin/config/reload", post(reload_config_api))
        .route(
            "/api/admin/config/reload-status",
            get(get_reload_status_api),
        )
        .route(
            "/api/admin/previews",
            get(list_previews_api).post(create_preview_api),
        )
        .route("/api/admin/previews/{id}", delete(revoke_preview_api))
        .route(
            "/api/admin/shares",
            get(list_shares_api).delete(revoke_all_shares_api),
        )
        .route("/api/admin/shares/{id}", delete(revoke_share_api))
        .route("/api/admin/questions", get(list_questions_api))
        .route(
            "/api/admin/questions/{id}/answer",
            post(answer_question_api),
        )
        .route(
            "/api/admin/questions/{id}/cancel",
            post(cancel_question_api),
        )
        .route("/api/admin/gemini-api/status", get(gemini_api_status_api))
        .route(
            "/api/admin/gemini-api/config",
            put(gemini_api_update_config_api),
        )
        .route(
            "/api/admin/gemini-api/install",
            post(gemini_api_install_api),
        )
        .route(
            "/api/admin/gemini-api/install-skill",
            post(gemini_api_install_skill_api),
        )
        .route("/api/admin/gemini-web/status", get(gemini_web_status_api))
        .route(
            "/api/admin/gemini-web/config",
            put(gemini_web_update_config_api),
        )
        .route(
            "/api/admin/gemini-web/install",
            post(gemini_web_install_api),
        )
        .route("/api/admin/gemini-web/start", post(gemini_web_start_api))
        .route("/api/admin/gemini-web/stop", post(gemini_web_stop_api))
        .route("/api/admin/gemini-web/models", get(gemini_web_models_api))
        .route("/api/admin/gemini-web/doctor", get(gemini_web_doctor_api))
        .route(
            "/api/admin/gemini-web/keepalive",
            post(gemini_web_keepalive_api),
        )
        .route("/api/admin/gemini-web/chat", post(gemini_web_chat_api))
        .route(
            "/api/admin/gemini-web/accounts",
            get(gemini_web_accounts_list_api),
        )
        .route(
            "/api/admin/gemini-web/accounts/chrome",
            get(gemini_web_accounts_chrome_api),
        )
        .route(
            "/api/admin/gemini-web/accounts/import/chrome",
            post(gemini_web_accounts_import_chrome_api),
        )
        .route(
            "/api/admin/gemini-web/accounts/import/cookie",
            post(gemini_web_accounts_import_cookie_api),
        )
        .route(
            "/api/admin/gemini-web/accounts/import/cdp",
            post(gemini_web_accounts_import_cdp_api),
        )
        .route(
            "/api/admin/gemini-web/accounts/{id}",
            delete(gemini_web_accounts_delete_api),
        )
        .route(
            "/api/admin/gemini-web/accounts/{id}/verify",
            post(gemini_web_accounts_verify_api),
        )
        .route(
            "/api/admin/gemini-web/accounts/{id}/usage",
            post(gemini_web_accounts_usage_api),
        )
        .route(
            "/api/admin/gemini-web/accounts/{id}/toggle",
            post(gemini_web_accounts_toggle_api),
        )
        .route("/api/admin/gemini-web/gems", get(gemini_web_gems_list_api))
        .route(
            "/api/admin/gemini-web/conversations/{cid}",
            delete(gemini_web_delete_conversation_api),
        )
        .route(
            "/api/admin/gemini-web/extension/rotate-token",
            post(gemini_web_extension_rotate_token_api),
        )
        .route(
            "/api/admin/gemini-web/to-api/rotate-key",
            post(gemini_web_to_api_rotate_key_api),
        )
        .route(
            "/api/admin/gemini-web/to-api/test",
            post(gemini_web_to_api_test_api),
        )
        .route(
            "/api/admin/gemini-web/extension/tabs/{tab_id}/stop",
            post(gemini_web_ext_tab_stop_api),
        )
        .route(
            "/api/admin/gemini-web/extension/tabs/{tab_id}/new-chat",
            post(gemini_web_ext_tab_new_chat_api),
        )
        .route(
            "/api/admin/gemini-web/extension/tabs/{tab_id}/models",
            get(gemini_web_ext_tab_list_models_api),
        )
        .route(
            "/api/admin/gemini-web/extension/tabs/{tab_id}/model",
            post(gemini_web_ext_tab_switch_model_api),
        )
        .route(
            "/api/admin/gemini-web/extension/tabs/{tab_id}/navigate",
            post(gemini_web_ext_tab_navigate_api),
        )
        .route(
            "/api/admin/gemini-web/extension/tabs/{tab_id}/sessions",
            get(gemini_web_ext_tab_sessions_api),
        )
        .route(
            "/api/admin/gemini-web/extension/tabs/{tab_id}/messages",
            get(gemini_web_ext_tab_messages_api),
        )
        .route(
            "/api/admin/gemini-web/extension/tabs/{tab_id}/open-session",
            post(gemini_web_ext_tab_open_session_api),
        )
        .route(
            "/api/admin/gemini-web/extension/tabs/{tab_id}/reload",
            post(gemini_web_ext_tab_reload_api),
        )
        .route(
            "/api/admin/gemini-web/extension/tabs/{tab_id}/probe-selectors",
            get(gemini_web_ext_tab_probe_selectors_api),
        )
        .route(
            "/api/admin/gemini-web/extension/download",
            get(gemini_web_ext_download_zip_api),
        )
        .route(
            "/api/admin/gemini-web/extension/profiles",
            get(gemini_web_ext_profiles_get_api).put(gemini_web_ext_profiles_put_api),
        )
        .route(
            "/api/admin/gemini-web/extension/profiles/reset",
            post(gemini_web_ext_profiles_reset_api),
        )
        .route(
            "/api/admin/patrol/cards",
            get(list_patrol_cards_api).post(upsert_patrol_card_api),
        )
        .route(
            "/api/admin/patrol/cards/{id}",
            delete(delete_patrol_card_api),
        )
        .route(
            "/api/admin/patrol/directives",
            get(list_patrol_directives_api).post(create_patrol_directive_api),
        )
        .route(
            "/api/admin/patrol/directives/{id}",
            delete(delete_patrol_directive_api),
        )
        .route(
            "/api/admin/workers",
            get(list_cli_workers_api).post(dispatch_cli_worker_api),
        )
        .route("/api/admin/bots/templates", get(list_bot_templates_api))
        .route("/api/admin/bots/sync-state", get(get_bot_sync_state_api))
        .route(
            "/api/admin/bots/dry-run-heartbeat",
            post(dry_run_bot_heartbeat_api),
        )
        .route(
            "/api/admin/bots/test-wake-email",
            post(test_bot_wake_email_api),
        )
        .route(
            "/api/admin/bots/messages",
            get(list_bot_messages_api).delete(clear_bot_messages_api),
        )
        .route("/api/admin/bots/dispatch", post(dispatch_bot_task_api))
        .route(
            "/api/admin/bots/dispatch/{dispatch_id}/cancel",
            post(cancel_bot_dispatch_api),
        )
        .route(
            "/api/admin/bots/dispatch/{dispatch_id}/children",
            get(list_bot_dispatch_children_api),
        )
        .route(
            "/api/admin/bots/dispatch/{dispatch_id}/delegate",
            post(delegate_bot_subtask_api),
        )
        .route(
            "/api/admin/bots/{id}/webhook",
            get(get_bot_webhook_info_api),
        )
        .route("/api/admin/bots/nudge", post(nudge_bot_room_api))
        .route(
            "/api/admin/bots/remote-schedules",
            post(upsert_remote_schedule_api),
        )
        .route(
            "/api/admin/bots/remote-schedules/{id}",
            delete(delete_remote_schedule_api),
        )
        .route("/api/admin/bots", get(list_bots_api).post(upsert_bot_api))
        .route("/api/admin/bots/{id}", delete(delete_bot_api))
        .route("/api/admin/mode", put(set_mode))
        .route("/api/admin/kill-switch", post(set_kill_switch))
        .route(
            "/api/admin/kill-switch/revoke-all",
            post(revoke_all_sessions_api),
        )
        .route("/api/admin/diagnostics/wire", get(get_wire_diag_api))
        .route("/api/admin/diagnostics/wire/arm", post(arm_wire_diag_api))
        .route(
            "/api/admin/diagnostics/wire/disarm",
            post(disarm_wire_diag_api),
        )
        .route(
            "/api/admin/diagnostics/health",
            get(get_dual_track_health_api),
        )
        .route(
            "/api/admin/diagnostics/export",
            get(export_sanitized_diagnostics_api),
        )
        .route("/api/admin/processes", get(list_processes))
        .route("/api/admin/processes/{id}/stop", post(stop_process))
        .route("/api/admin/terminals", get(list_terminals_api))
        .route("/api/admin/terminals/{id}", delete(close_terminal_api))
        .route(
            "/api/admin/clients/export-manifests",
            get(export_client_manifests_api),
        )
        .route(
            "/api/admin/clients/export-bundle.zip",
            get(export_client_bundle_zip_api),
        )
        .route("/api/admin/nodes", get(list_nodes_api))
        .route("/api/admin/nodes/{name}/ping", post(ping_node_api))
        .route("/api/admin/nodes/{name}/shutdown", post(shutdown_node_api))
        .route(
            "/api/admin/oauth/device/pending",
            get(list_pending_device_codes_api),
        )
        .route(
            "/api/admin/oauth/device/approve",
            post(approve_device_code_api),
        )
        .route("/api/admin/inflight", get(list_inflight_api))
        .route("/api/admin/inflight/{id}/cancel", post(cancel_inflight_api))
        .route(
            "/api/admin/workspaces",
            get(list_workspaces).post(add_workspace),
        )
        .route(
            "/api/admin/workspaces/{name}",
            put(update_workspace).delete(delete_workspace),
        )
        .route(
            "/api/admin/workspaces/{name}/mcpignore",
            get(get_mcpignore).put(put_mcpignore),
        )
        .route(
            "/api/admin/workspaces/{name}/vision",
            get(get_workspace_vision_api).put(put_workspace_vision_api),
        )
        .route(
            "/api/admin/workspaces/{name}/vision/generate",
            post(generate_workspace_vision_api),
        )
        .route(
            "/api/admin/workspaces/{name}/files",
            get(list_workspace_files_api),
        )
        .route(
            "/api/admin/workspaces/{name}/tasks",
            get(list_workspace_tasks_api).post(create_workspace_task_api),
        )
        .route(
            "/api/admin/workspaces/{name}/tasks/{task_id}",
            get(get_workspace_task_api)
                .put(update_workspace_task_api)
                .delete(delete_workspace_task_api),
        )
        .route(
            "/api/admin/workspaces/{name}/tasks/{task_id}/snapshots",
            get(list_task_snapshots_api),
        )
        .route(
            "/api/admin/workspaces/{name}/worktrees",
            get(list_workspace_worktrees_api),
        )
        .route(
            "/api/admin/workspaces/{name}/tasks/{task_id}/worktree",
            post(create_task_worktree_api).delete(delete_task_worktree_api),
        )
        .route(
            "/api/admin/workspaces/{name}/tasks/{task_id}/worktree/diff",
            get(get_task_worktree_diff_api),
        )
        .route("/api/admin/policies", get(list_policies))
        .route("/api/admin/policies/{id}", put(update_policy))
        .route(
            "/api/admin/upstreams",
            get(list_upstreams).post(create_upstream),
        )
        .route(
            "/api/admin/upstreams/{id}",
            put(update_upstream).delete(delete_upstream),
        )
        .route("/api/admin/upstreams/{id}/refresh", post(refresh_upstream))
        .route("/api/admin/limits", put(update_limits))
        .route("/api/admin/tokens", get(list_tokens).post(create_token))
        .route("/api/admin/tokens/{id}/policy", put(update_token_policy))
        .route(
            "/api/admin/tokens/{id}/workspaces",
            put(update_token_workspaces),
        )
        .route("/api/admin/tokens/{id}/expires", put(update_token_expires))
        .route("/api/admin/tokens/{id}/profile", put(update_token_profile))
        .route(
            "/api/admin/tokens/{id}/auth-compat",
            put(update_token_auth_compat),
        )
        .route("/api/admin/tokens/{id}/revoke", post(revoke_token))
        .route("/api/admin/tokens/{id}/restore", post(restore_token))
        .route(
            "/api/admin/tokens/{id}",
            put(update_token_meta).delete(delete_token),
        )
        .route(
            "/api/admin/oauth-clients",
            get(list_oauth_clients).post(create_oauth_client),
        )
        .route(
            "/api/admin/oauth-clients/{client_id}",
            put(update_oauth_client).delete(delete_oauth_client),
        )
        .route("/api/admin/fs/browse", get(browse_fs))
        .route("/api/admin/audits", get(list_audits))
        .route("/api/admin/audits/export", get(export_audits))
        .route("/api/admin/audits/purge", post(purge_audits))
        .route(
            "/api/admin/security/guards",
            get(get_security_guards).put(update_security_guards),
        )
        .route("/api/admin/approvals", get(list_pending_approvals))
        .route("/api/admin/approvals/{id}/decide", post(decide_approval))
        .route(
            "/api/admin/approvals/clear-session",
            post(clear_session_approvals),
        )
        .route("/api/admin/doctor", get(run_doctor_api))
        .route(
            "/api/admin/tool-groups",
            get(list_tool_groups_api).post(create_tool_group_api),
        )
        .route(
            "/api/admin/tool-groups/budgets",
            get(list_tool_group_budgets_api),
        )
        .route(
            "/api/admin/tool-groups/{id}",
            put(update_tool_group_api).delete(delete_tool_group_api),
        )
        .route("/api/admin/security/tool-pins", get(list_tool_pins_api))
        .route(
            "/api/admin/security/tool-pins/approve",
            post(approve_tool_pin_api),
        )
        .route(
            "/api/admin/security/tool-pins/remove",
            post(remove_tool_pin_api),
        )
        .route("/api/admin/clients/detect", get(detect_local_clients_api))
        .route("/api/admin/clients/sync", post(sync_local_client_api))
        .route(
            "/api/admin/clients/discover-upstreams",
            get(discover_local_client_upstreams_api),
        )
        .route(
            "/api/admin/clients/import-upstreams",
            post(import_local_client_upstreams_api),
        )
        .route(
            "/api/admin/protocol-bridge/jsonl-prompt",
            get(export_jsonl_prompt_api),
        )
        .route(
            "/api/admin/protocol-bridge/rest-tools",
            get(list_rest_bridges_api).post(create_rest_bridge_api),
        )
        .route(
            "/api/admin/protocol-bridge/rest-tools/{id}",
            put(update_rest_bridge_api).delete(delete_rest_bridge_api),
        )
        .route(
            "/api/admin/protocol-bridge/rest-tools/{id}/test",
            post(test_rest_bridge_api),
        )
        .route("/api/admin/rustxng/status", get(get_rustxng_status_api))
        .route("/api/admin/rustxng/config", put(update_rustxng_config_api))
        .route("/api/admin/rustxng/start", post(start_rustxng_api))
        .route("/api/admin/rustxng/stop", post(stop_rustxng_api))
        .route(
            "/api/admin/rustxng/test-search",
            post(test_rustxng_search_api),
        )
        .route("/api/admin/ops/overview", get(get_ops_overview_api))
        .route("/api/admin/ops/tasks", post(create_ops_task_api))
        .route(
            "/api/admin/ops/tasks/{id}",
            put(update_ops_task_api).delete(delete_ops_task_api),
        )
        .route(
            "/api/admin/ops/tasks/{id}/generate-script",
            post(generate_ops_script_api),
        )
        .route(
            "/api/admin/ops/tasks/{id}/approve",
            post(approve_ops_script_api),
        )
        .route("/api/admin/ops/tasks/{id}/run", post(run_ops_task_api))
        .route("/api/admin/ops/reports", get(list_ops_reports_api))
        .route("/api/admin/ops/reports/{id}", delete(delete_ops_report_api))
        .route("/api/admin/ops/notify", put(update_ops_notify_api))
        .route("/api/admin/ops/notify/test", post(test_ops_notify_api))
        .route(
            "/api/admin/channels/overview",
            get(get_channels_overview_api),
        )
        .route("/api/admin/channels/items", post(create_channel_api))
        .route(
            "/api/admin/channels/items/{id}",
            put(update_channel_api).delete(delete_channel_api),
        )
        .route(
            "/api/admin/channels/items/{id}/send",
            post(send_channel_api),
        )
        .route(
            "/api/admin/channels/messages",
            get(list_channel_messages_api).delete(clear_channel_messages_api),
        )
        .route("/api/admin/channels/market", get(get_channels_market_api))
        .route("/api/admin/agent-logs", get(list_agent_logs_api))
        .route("/api/admin/agent-logs/{id}", delete(delete_agent_log_api))
        .route(
            "/api/admin/magpie/config",
            get(get_magpie_config_api).put(update_magpie_config_api),
        )
        .route("/api/admin/magpie/toggle", post(toggle_magpie_enabled_api))
        .route("/api/admin/magpie/test", post(test_magpie_connection_api))
        .route("/api/admin/sessions", get(list_sessions_api))
        .route(
            "/api/admin/sessions/{session_key}",
            get(get_session_detail_api).delete(delete_session_api),
        )
        .route("/api/admin/usage/overview", get(get_usage_overview_api))
        .route("/api/admin/usage/requests", get(list_usage_requests_api))
        .route("/api/admin/chat/providers", get(get_chat_providers_api))
        .route(
            "/api/admin/chat/instructions",
            put(update_chat_instructions_api),
        )
        .route("/api/admin/chat/send", post(chat_send_api))
        .route("/api/admin/chat/stream", post(chat_stream_api))
        .route("/api/admin/chat/approve", post(chat_approve_api))
        .route("/api/admin/chat/threads", get(list_chat_threads_api))
        .route(
            "/api/admin/chat/threads/{thread_id}",
            put(rename_chat_thread_api).delete(delete_chat_thread_api),
        )
        .route("/api/admin/settings", get(get_settings))
        .route("/api/admin/account", put(update_account))
        .route("/api/admin/account/totp/status", get(totp_status_api))
        .route("/api/admin/account/totp/setup", post(totp_setup_api))
        .route("/api/admin/account/totp/enable", post(totp_enable_api))
        .route("/api/admin/account/totp/disable", post(totp_disable_api))
        .route("/api/admin/network", put(update_network))
        .route("/api/admin/mcp-identity", put(update_mcp_identity))
        .route("/api/admin/tunnel/status", get(get_tunnel_status_api))
        .route("/api/admin/tunnel/config", put(update_tunnel_config_api))
        .route("/api/admin/tunnel/start", post(start_tunnel_api))
        .route("/api/admin/tunnel/stop", post(stop_tunnel_api))
        .route(
            "/api/admin/quick-phrases",
            get(get_quick_phrases_api).put(update_quick_phrases_api),
        )
        .route(
            "/api/admin/quick-phrases/open-picker",
            post(open_quick_phrase_picker_api),
        )
        .route("/api/admin/export-agent-bundle", post(export_agent_bundle))
        .route("/api/admin/snapshots", get(list_snapshots))
        .route("/api/admin/snapshots/{id}/diff", get(snapshot_diff))
        .route(
            "/api/admin/snapshots/{id}/rollback",
            post(rollback_snapshot),
        )
        .route(
            "/api/admin/snapshots/batch-rollback",
            post(batch_rollback_snapshots),
        )
        .route(
            "/api/admin/skills",
            get(list_admin_skills).post(save_admin_skill),
        )
        .route("/api/admin/skills/config", put(update_skills_config))
        .route(
            "/api/admin/skills/{name}",
            get(get_admin_skill_content).delete(delete_admin_skill),
        )
        // Magpie-compatible Plugin System APIs
        .route("/api/admin/plugins", get(list_plugins_api))
        .route("/api/admin/plugins/add", post(add_plugin_api))
        .route("/api/admin/plugins/reload", post(reload_plugins_api))
        .route("/api/admin/plugins/reorder", post(reorder_plugins_api))
        .route(
            "/api/admin/plugins/local-magpie",
            get(scan_local_magpie_api),
        )
        .route(
            "/api/admin/plugins/settings",
            put(update_plugins_settings_api),
        )
        .route("/api/admin/plugins/discover", get(discover_plugins_api))
        .route("/api/admin/plugins/detail", get(plugin_detail_api))
        .route(
            "/api/admin/plugins/{id}/enabled",
            put(toggle_plugin_enabled_api),
        )
        .route(
            "/api/admin/plugins/{id}/options",
            put(update_plugin_options_api),
        )
        .route(
            "/api/admin/plugins/{id}/auth",
            get(get_plugin_auth_api)
                .put(set_plugin_auth_api)
                .delete(delete_plugin_auth_api),
        )
        .route(
            "/api/admin/plugins/{id}/tools/{tool_name}/call",
            post(call_plugin_tool_api),
        )
        .route("/api/admin/plugins/{id}", delete(remove_plugin_api))
        .route("/api/plugin-pages/read", post(plugin_pages_read_api))
        .route("/api/plugin-pages/options", post(plugin_pages_options_api))
        .layer(middleware::from_fn_with_state(
            Arc::clone(&state),
            plugin_route_gate_middleware,
        ))
        .layer(middleware::from_fn_with_state(
            Arc::clone(&state),
            admin_auth_middleware,
        ))
        .with_state(state);

    public
        .merge(protected)
        .layer(DefaultBodyLimit::max(8 * 1024 * 1024))
        .layer(middleware::from_fn(admin_origin_guard_middleware))
}

#[cfg(test)]
mod admin_origin_tests {
    use super::*;

    #[test]
    fn test_validate_admin_write_origin_headers() {
        assert!(validate_admin_write_origin_headers(
            &http::Method::GET,
            Some("https://evil.example"),
            Some("home.example.com")
        )
        .is_ok());

        assert!(validate_admin_write_origin_headers(
            &http::Method::POST,
            None,
            Some("127.0.0.1:8787")
        )
        .is_ok());

        assert!(validate_admin_write_origin_headers(
            &http::Method::POST,
            Some("https://home.example.com"),
            Some("home.example.com")
        )
        .is_ok());

        assert!(validate_admin_write_origin_headers(
            &http::Method::DELETE,
            Some("http://localhost:5173"),
            Some("127.0.0.1:8787")
        )
        .is_ok());

        assert!(validate_admin_write_origin_headers(
            &http::Method::POST,
            Some("https://evil.example"),
            Some("127.0.0.1:8787")
        )
        .is_err());
    }
}
