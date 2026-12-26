const TOKEN_KEY = 'mcp_admin_session_token';

/**
 * Returns true when the Admin UI is opened with `?demo=1`.
 * In demo mode, all API calls return synthetic local fixtures with zero real network requests.
 */
export function isDemoMode(): boolean {
  if (typeof window === 'undefined') return false;
  return new URLSearchParams(window.location.search).get('demo') === '1';
}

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

export const ADMIN_UNAUTHORIZED_EVENT = 'mcp-admin-unauthorized';

export function isSafeHttpUrl(raw?: string | null): boolean {
  if (!raw) return false;
  const trimmed = raw.trim();
  return /^https?:\/\//i.test(trimmed);
}

/**
 * Allows `http(s)://` URLs as well as strictly single-slash same-origin paths (e.g. `/_tunnel/...`),
 * rejecting protocol-relative (`//evil.com`) and dangerous schemes (`javascript:`, `data:`).
 */
export function isSafeNavigableUrl(raw?: string | null): boolean {
  if (!raw) return false;
  const trimmed = raw.trim();
  if (/^https?:\/\//i.test(trimmed)) return true;
  return trimmed.startsWith('/') && !trimmed.startsWith('//');
}

export async function apiFetch<T>(path: string, init?: RequestInit): Promise<T> {
  if (isDemoMode()) {
    const { resolveDemoApiResponse } = await import('./demoData');
    return resolveDemoApiResponse(path, init?.method || 'GET') as T;
  }
  const token = getAdminToken();
  const isFormData = typeof FormData !== 'undefined' && init?.body instanceof FormData;
  const headers: Record<string, string> = {
    ...(isFormData ? {} : { 'Content-Type': 'application/json' }),
    ...(init?.headers as Record<string, string> | undefined),
  };
  if (token) {
    headers['x-admin-token'] = token;
  }
  const signal =
    init?.signal ??
    (typeof AbortSignal !== 'undefined' && typeof AbortSignal.timeout === 'function'
      ? AbortSignal.timeout(30_000)
      : undefined);
  let resp: Response;
  try {
    resp = await fetch(path, {
      ...init,
      credentials: init?.credentials ?? 'same-origin',
      signal,
      headers,
    });
  } catch (err: unknown) {
    if (err instanceof DOMException && (err.name === 'TimeoutError' || err.name === 'AbortError')) {
      throw new Error('请求超时，请检查本地服务或网络连接状态');
    }
    if (err instanceof TypeError) {
      throw new Error('无法连接到管理服务，请确认 mcp-server-box 正在运行');
    }
    throw err;
  }
  if (resp.status === 401) {
    setAdminToken(null);
    if (typeof window !== 'undefined') {
      window.dispatchEvent(new Event(ADMIN_UNAUTHORIZED_EVENT));
    }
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
  active_bind?: string;
  restart_required?: boolean;
  started_at: string;
  uptime_secs: number;
  mode: 'readonly' | 'readwrite';
  kill_switch: boolean;
  workspace_count: number;
  active_token_count: number;
  running_processes: number;
  recent_blocked_count?: number;
  enabled_plugins?: string[];
  plugin_count?: number;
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
  is_dir?: boolean;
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

export interface MagpiePageManifest {
  title: string;
  titles?: Record<string, string>;
  file: string;
  icon?: string | null;
  replaces?: string | null;
}

export interface MagpiePanelManifest {
  slot: string;
  file: string;
  title: string;
  titles?: Record<string, string>;
}

export interface PluginPanelRuntime {
  index: number;
  slot: string;
  title: string;
  titles?: Record<string, string>;
  url: string;
}

export interface LoadedPlugin {
  id: string;
  spec: string;
  name: string;
  version: string;
  description: string;
  summary_zh: string;
  kind: 'page' | 'tools' | 'middleware' | 'provider' | 'agent' | 'privacy' | string;
  builtin: boolean;
  enabled: boolean;
  icon?: string | null;
  page?: MagpiePageManifest | null;
  panels: MagpiePanelManifest[];
  panel_urls?: PluginPanelRuntime[];
  permissions: string[];
  options: Record<string, unknown>;
  default_options: Record<string, unknown>;
  page_token?: string | null;
  page_url?: string | null;
  tools: string[];
  source_type: 'builtin' | 'local' | 'npm' | 'git' | string;
  load_error?: string | null;
}

export interface DiscoverPluginItem {
  spec: string;
  name: string;
  description: string;
  summary_zh: string;
  kind: string;
  icon?: string | null;
  installed: boolean;
  official: boolean;
  repo_url?: string | null;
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

export type SandboxMode = 'off' | 'auto' | 'native' | 'srt';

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
  sandbox_mode?: SandboxMode | null;
  sandbox_allowed_domains?: string[];
  runtime: UpstreamRuntimeStatus;
}

export interface AllowedAppEntry {
  alias: string;
  path: string;
  args?: string[];
  description?: string;
}

export interface PolicyProfile {
  id: string;
  name: string;
  level: 'low' | 'medium' | 'full' | string;
  description: string;
  enabled_tools: Record<string, boolean>;
  shell_whitelist: string[];
  proc_whitelist: string[];
  allowed_apps?: AllowedAppEntry[];
  allowed_services?: string[];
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
  app_name?: string;
  account?: string;
  token_prefix: string;
  token?: string | null;
  policy_id: string;
  allowed_workspaces: string[];
  created_at: string;
  expires_at: string | null;
  ip_whitelist: string[];
  tool_profile?: string;
  allow_url_token?: boolean;
  allow_basic_auth?: boolean;
  revoked: boolean;
  last_used_at?: string | null;
  today_calls?: number;
  total_calls?: number;
}

export interface DualTrackHealth {
  local_ok: boolean;
  local_port: number;
  local_status: string;
  public_mode: 'sidecar' | 'external' | 'local_only' | string;
  public_configured: boolean;
  public_tunnel_connected: boolean;
  public_discovery_ok: boolean | null;
  public_status: string;
  checked_at: string;
}

export interface SanitizedDiagnosticsBundle {
  schema_version: string;
  exported_at: string;
  app_version: string;
  os: string;
  arch: string;
  privacy_notice: string;
  dual_health: DualTrackHealth;
  config_summary: Record<string, unknown>;
  checks: { code: string; level: string; passed: boolean }[];
  audit_summary_24h: {
    window_hours: number;
    total_calls: number;
    error_calls: number;
    blocked_calls: number;
  };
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
  app_name?: string;
  account?: string;
  client_secret_prefix: string | null;
  client_secret?: string | null;
  default_policy_id: string;
  allowed_workspaces: string[];
  redirect_uris: string[];
  auto_approve?: boolean;
  created_at: string;
  last_used_at?: string | null;
  today_calls?: number;
  total_calls?: number;
}

export interface DashboardSessionItem {
  session_key: string;
  title: string;
  workspace: string;
  task_id: string;
  source_agent: string;
  conversation_count: number;
  mcp_tool_calls: number;
  first_at: string;
  last_at: string;
}

export interface PortPreviewItem {
  id: string;
  port: number;
  label: string;
  created_by: string;
  created_at: string;
  expires_at: string;
  remaining_secs: number;
  preview_url: string;
}

export interface AsyncQuestionItem {
  id: string;
  workspace: string;
  task_id: string;
  session_key: string;
  source_agent: string;
  question: string;
  options: string[];
  status: string;
  answer: string | null;
  answered_by: string | null;
  created_at: string;
  expires_at: string;
  answered_at: string | null;
}

export interface InflightRequestItem {
  id: string;
  tool_name: string;
  alias_of?: string;
  client_name: string;
  workspace: string;
  args_summary: string;
  started_at: string;
  elapsed_ms: number;
  cancelling: boolean;
  cancellable: boolean;
}

export interface CooldownStatusItem {
  scope: 'model' | 'gateway';
  key: string;
  reason: string;
  status_code: number;
  remaining_secs: number;
  until: string;
}

export interface InflightResponse {
  items: InflightRequestItem[];
  count: number;
  cooldowns: CooldownStatusItem[];
}
