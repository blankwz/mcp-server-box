use super::auth::extract_client;
use super::{workflows, McpBoxHandler};
use rmcp::model::{
    Annotated, GetPromptRequestParams, GetPromptResult, ListPromptsResult, ListResourcesResult,
    PaginatedRequestParams, Prompt, PromptMessage, PromptMessageRole, RawResource,
    ReadResourceRequestParams, ReadResourceResult, ResourceContents,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer};

impl McpBoxHandler {
    pub(super) async fn handle_list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, McpError> {
        let client = extract_client(&self.state, &context);
        let cfg = self.state.config.read().await;
        if cfg.security.kill_switch {
            return Ok(ListPromptsResult::with_all_items(vec![]));
        }
        let mut prompts = workflows::builtin_workflow_prompts();
        if cfg.is_tool_enabled_for_policy(&client.policy_id, "skill_read") {
            let authorized_ws: Vec<crate::config::WorkspaceConfig> = cfg
                .workspaces
                .iter()
                .filter(|ws| {
                    client.allowed_workspaces.is_empty()
                        || client.allowed_workspaces.iter().any(|w| w == &ws.name)
                })
                .cloned()
                .collect();
            prompts.extend(
                crate::skills::discover_local_skills(&cfg.skills, &authorized_ws)
                    .into_iter()
                    .map(|s| {
                        let desc = if s.description.is_empty() {
                            Some(format!("Load local host skill '{}'", s.name))
                        } else {
                            Some(s.description)
                        };
                        Prompt::new(s.name, desc, None)
                    }),
            );
        }
        Ok(ListPromptsResult::with_all_items(prompts))
    }

    pub(super) async fn handle_get_prompt(
        &self,
        request: GetPromptRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResult, McpError> {
        let client = extract_client(&self.state, &context);
        let cfg = self.state.config.read().await;
        if cfg.security.kill_switch {
            return Err(McpError::invalid_request(
                "KILLED_BY_KILL_SWITCH: server kill switch is active",
                None,
            ));
        }
        if let Some((desc, messages)) = workflows::get_builtin_workflow_prompt(&request.name) {
            return Ok(GetPromptResult::new(messages).with_description(desc));
        }
        if !cfg.is_tool_enabled_for_policy(&client.policy_id, "skill_read") {
            return Err(McpError::invalid_request(
                "POLICY_DENIED: skill_read is disabled for this token policy",
                None,
            ));
        }
        let authorized_ws: Vec<crate::config::WorkspaceConfig> = cfg
            .workspaces
            .iter()
            .filter(|ws| {
                client.allowed_workspaces.is_empty()
                    || client.allowed_workspaces.iter().any(|w| w == &ws.name)
            })
            .cloned()
            .collect();
        let (skill, _file, content) =
            crate::skills::read_skill_file(&cfg.skills, &authorized_ws, &request.name, None, false)
                .map_err(|e| McpError::invalid_params(e.to_string(), None))?;
        let mut res = GetPromptResult::new(vec![PromptMessage::new_text(
            PromptMessageRole::User,
            format!(
                "Follow the instructions in local host skill '{}' below:\n\n{}",
                skill.name, content
            ),
        )]);
        if !skill.description.is_empty() {
            res = res.with_description(skill.description);
        }
        Ok(res)
    }

    pub(super) async fn handle_list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, McpError> {
        let client = extract_client(&self.state, &context);
        let cfg = self.state.config.read().await;
        if cfg.security.kill_switch {
            return Ok(ListResourcesResult::with_all_items(vec![]));
        }

        let mut resources = vec![
            Annotated::new(
                RawResource {
                    uri: "mcpbox://workspaces".to_string(),
                    name: "Authorized Workspaces".to_string(),
                    title: Some("已授权项目工作区列表".to_string()),
                    description: Some(
                        "JSON overview of authorized project workspaces and permissions"
                            .to_string(),
                    ),
                    mime_type: Some("application/json".to_string()),
                    size: None,
                    icons: None,
                    meta: None,
                },
                None,
            ),
            Annotated::new(
                RawResource {
                    uri: "mcpbox://audits/recent".to_string(),
                    name: "Recent Audit Logs".to_string(),
                    title: Some("最近 20 条工具审计记录".to_string()),
                    description: Some(
                        "Recent MCP tool invocations and statuses (redacted)".to_string(),
                    ),
                    mime_type: Some("application/json".to_string()),
                    size: None,
                    icons: None,
                    meta: None,
                },
                None,
            ),
        ];

        for ws in &cfg.workspaces {
            let allowed = client.allowed_workspaces.is_empty()
                || client.allowed_workspaces.iter().any(|w| w == &ws.name);
            if !allowed {
                continue;
            }
            resources.push(Annotated::new(
                RawResource {
                    uri: format!("mcpbox://workspace/{}/tasks", ws.name),
                    name: format!("{} Tasks", ws.name),
                    title: Some(format!("项目「{}」任务清单", ws.name)),
                    description: Some(format!(
                        "Markdown tasks inside workspace '{}' (.mcp-server-box/tasks/)",
                        ws.name
                    )),
                    mime_type: Some("application/json".to_string()),
                    size: None,
                    icons: None,
                    meta: None,
                },
                None,
            ));
        }

        Ok(ListResourcesResult::with_all_items(resources))
    }

    pub(super) async fn handle_read_resource(
        &self,
        request: ReadResourceRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResult, McpError> {
        let client = extract_client(&self.state, &context);
        let cfg = self.state.config.read().await;
        if cfg.security.kill_switch {
            return Err(McpError::invalid_request(
                "KILLED_BY_KILL_SWITCH: server kill switch is active",
                None,
            ));
        }
        let redaction_cfg = cfg.security.redaction.clone();
        let uri = request.uri.trim();

        let raw_json = if uri == "mcpbox://workspaces" {
            let list: Vec<serde_json::Value> = cfg
                .workspaces
                .iter()
                .filter(|ws| {
                    client.allowed_workspaces.is_empty()
                        || client.allowed_workspaces.iter().any(|w| w == &ws.name)
                })
                .map(|ws| {
                    serde_json::json!({
                        "name": ws.name,
                        "aliases": ws.aliases,
                        "permission": format!("{:?}", ws.permission),
                        "description": ws.description,
                    })
                })
                .collect();
            serde_json::to_string_pretty(&list).unwrap_or_else(|_| "[]".to_string())
        } else if uri == "mcpbox://audits/recent" {
            let rows: Vec<_> = self
                .state
                .db
                .query_audits(None, None, None, None, 100)
                .unwrap_or_default()
                .into_iter()
                .filter(|r| {
                    r.token_name == client.token_name
                        && (client.allowed_workspaces.is_empty()
                            || r.workspace.is_empty()
                            || client.allowed_workspaces.iter().any(|w| w == &r.workspace))
                })
                .take(20)
                .collect();
            serde_json::to_string_pretty(&rows).unwrap_or_else(|_| "[]".to_string())
        } else if let Some(rest) = uri.strip_prefix("mcpbox://workspace/") {
            if let Some(ws_name) = rest.strip_suffix("/tasks") {
                let allowed = client.allowed_workspaces.is_empty()
                    || client.allowed_workspaces.iter().any(|w| w == ws_name);
                if !allowed {
                    return Err(McpError::invalid_request(
                        format!(
                            "WORKSPACE_FORBIDDEN: workspace '{}' not allowed for token",
                            ws_name
                        ),
                        None,
                    ));
                }
                let ws = cfg.find_workspace(ws_name).ok_or_else(|| {
                    McpError::invalid_params(format!("workspace '{}' not found", ws_name), None)
                })?;
                let tasks =
                    crate::tasks::list_workspace_tasks(std::path::Path::new(&ws.path), None)
                        .unwrap_or_default();
                serde_json::to_string_pretty(&tasks).unwrap_or_else(|_| "[]".to_string())
            } else {
                return Err(McpError::invalid_params(
                    format!("unsupported resource URI '{}'", uri),
                    None,
                ));
            }
        } else {
            return Err(McpError::invalid_params(
                format!("unknown resource URI '{}'", uri),
                None,
            ));
        };

        let (safe_text, _) = crate::redaction::redact_text(&raw_json, &redaction_cfg);
        Ok(ReadResourceResult::new(vec![ResourceContents::text(
            safe_text,
            uri.to_string(),
        )]))
    }
}
