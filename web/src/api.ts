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
  bind: string;
  started_at: string;
  uptime_secs: number;
  mode: 'readonly' | 'readwrite';
  kill_switch: boolean;
  workspace_count: number;
  active_token_count: number;
  running_processes: number;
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
}

export interface PolicyProfile {
  id: string;
  name: string;
  level: 'low' | 'medium' | 'full' | string;
  description: string;
  enabled_tools: Record<string, boolean>;
  shell_whitelist: string[];
  proc_whitelist: string[];
}

export interface PoliciesOverview {
  policies: PolicyProfile[];
  max_output_bytes: number;
  shell_timeout_secs: number;
}

export interface TokenItem {
  id: string;
  name: string;
  token_prefix: string;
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
}
