const TOKEN_KEY = 'mcp_admin_session_token';

export function getAdminToken(): string | null {
  return sessionStorage.getItem(TOKEN_KEY);
}

export function setAdminToken(token: string | null) {
  if (token) {
    sessionStorage.setItem(TOKEN_KEY, token);
  } else {
    sessionStorage.removeItem(TOKEN_KEY);
  }
}

export async function apiFetch<T>(path: string, init?: RequestInit): Promise<T> {
  const token = getAdminToken();
  const headers: Record<string, string> = {
    'Content-Type': 'application/json',
    ...(init?.headers as Record<string, string> | undefined),
  };
  if (token) {
    headers['x-admin-token'] = token;
  }
  const resp = await fetch(path, { ...init, headers });
  if (resp.status === 401) {
    setAdminToken(null);
    throw new Error('UNAUTHORIZED');
  }
  const data = await resp.json().catch(() => ({}));
  if (!resp.ok) {
    throw new Error(data.error || `HTTP ${resp.status}`);
  }
  return data as T;
}

export interface ServerStatus {
  version: string;
  dev_mode?: boolean;
  bind: string;
  started_at: string;
  uptime_secs: number;
  mode: 'readonly' | 'readwrite';
  kill_switch: boolean;
  workspace_count: number;
  active_token_count: number;
  running_processes: number;
  tunnel?: {
    running: boolean;
    auto_start: boolean;
    public_url?: string | null;
    tunnel_state?: string | null;
  };
}

export interface LanInterface {
  interface: string;
  ip: string;
  prefix: number;
  is_private: boolean;
}

export interface SystemSettings {
  username: string;
  session_ttl_hours: number;
  bind: string;
  host: string;
  port: number;
  active_bind: string;
  restart_required: boolean;
  ip_whitelist?: string[];
  lan_interfaces?: LanInterface[];
  config_path?: string;
  db_path: string;
  os: string;
  arch: string;
  mcp_title?: string | null;
  mcp_icon_url?: string | null;
}

export interface ManagedProcess {
  id: string;
  workspace: string;
  command: string;
  pid: number | null;
  status: string;
  exit_code: number | null;
  started_at: string;
}

export interface WorkspaceItem {
  name: string;
  path: string;
  permission: 'RO' | 'RW';
  description?: string;
  aliases?: string[];
}

export interface BrowseFsEntry {
  name: string;
  path: string;
  has_git: boolean;
}

export interface BrowseFsResponse {
  current_path: string;
  parent_path: string | null;
  entries: BrowseFsEntry[];
}

export type DesktopExecutionMode = 'dry_run' | 'background' | 'drive';

export interface DesktopPolicy {
  max_mode: DesktopExecutionMode;
  allowed_apps: string[];
  excluded_apps: string[];
  redact_passwords: boolean;
  allow_raw_coordinates: boolean;
  blocked_hotkeys: string[];
  sensitive_action_keywords: string[];
}

export type UpstreamPolicyMode = 'deny_all' | 'readonly_only' | 'allowlist' | 'allow_all';

export interface UpstreamPolicyRule {
  mode: UpstreamPolicyMode;
  allowed_tools: string[];
  denied_tools: string[];
}

export interface UpstreamToolSummary {
  name: string;
  prefixed_name: string;
  description: string;
  read_only_hint: boolean;
}

export interface UpstreamRuntimeStatus {
  status: 'connected' | 'error' | 'disabled' | 'unprobed' | string;
  last_refreshed_at: string | null;
  last_error: string | null;
  latency_ms: number | null;
  tools: UpstreamToolSummary[];
}

export interface UpstreamMcpItem {
  id: string;
  name: string;
  enabled: boolean;
  transport: 'http' | 'stdio';
  url: string | null;
  has_auth_token: boolean;
  auth_token_preview: string | null;
  command: string | null;
  args: string[];
  env_keys: string[];
  tool_prefix: string;
  timeout_secs: number;
  runtime: UpstreamRuntimeStatus;
}

export interface PolicyProfile {
  id: string;
  name: string;
  level: 'low' | 'medium' | 'full' | string;
  description: string;
  enabled_tools: Record<string, boolean>;
  shell_whitelist: string[];
  proc_whitelist: string[];
  desktop_policy?: DesktopPolicy;
  default_upstream_mode?: UpstreamPolicyMode;
  upstream_rules?: Record<string, UpstreamPolicyRule>;
}

export interface PoliciesOverview {
  policies: PolicyProfile[];
  max_output_bytes: number;
  shell_timeout_secs: number;
  blocked_command_patterns?: string[];
}

export interface TokenItem {
  id: string;
  name: string;
  token_prefix: string;
  token?: string | null;
  policy_id: string;
  allowed_workspaces: string[];
  created_at: string;
  expires_at: string | null;
  ip_whitelist: string[];
  revoked: boolean;
}

export interface AuditRecord {
  id: number;
  timestamp: string;
  token_name: string;
  client_ip: string;
  workspace?: string;
  request_host?: string;
  forward_via?: string;
  tool_name: string;
  args_summary: string;
  duration_ms: number;
  status: string;
  error_message: string | null;
}

export interface SnapshotItem {
  id: number;
  batch_id: string;
  timestamp: string;
  token_name: string;
  workspace: string;
  rel_path: string;
  abs_path: string;
  operation: string;
  existed: boolean;
  size_bytes: number;
  rolled_back: boolean;
  task_id?: string;
}

export interface DiffLine {
  kind: 'same' | 'add' | 'del';
  old_line: number | null;
  new_line: number | null;
  text: string;
}

export interface SnapshotDiffResponse {
  summary: SnapshotItem;
  current_exists: boolean;
  is_binary: boolean;
  original_text: string;
  current_text: string;
  added: number;
  removed: number;
  diff_lines: DiffLine[];
}

export interface OAuthClientItem {
  client_id: string;
  name: string;
  client_secret_prefix: string | null;
  client_secret?: string | null;
  default_policy_id: string;
  allowed_workspaces: string[];
  redirect_uris: string[];
  created_at: string;
}
