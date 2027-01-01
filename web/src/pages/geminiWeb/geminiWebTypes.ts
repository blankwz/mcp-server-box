export function formatAccountUsage(u?: Record<string, unknown> | null): string {
  if (!u || typeof u !== 'object') return '-';
  const parts: string[] = [];
  const current = u.current as { used_ratio?: number; remaining?: number | null } | undefined;
  if (current && typeof current === 'object') {
    if (typeof current.remaining === 'number') {
      parts.push(`5h余 ${current.remaining}`);
    } else if (typeof current.used_ratio === 'number') {
      const remPct = Math.max(0, Math.round((1 - current.used_ratio) * 100));
      parts.push(`5h余 ${remPct}%`);
    }
  }
  const weekly = u.weekly as { used_ratio?: number; remaining?: number | null } | undefined;
  if (weekly && typeof weekly === 'object') {
    if (typeof weekly.remaining === 'number') {
      parts.push(`周余 ${weekly.remaining}`);
    } else if (typeof weekly.used_ratio === 'number') {
      const remPct = Math.max(0, Math.round((1 - weekly.used_ratio) * 100));
      parts.push(`周余 ${remPct}%`);
    }
  }
  if (typeof u.remaining_credits === 'number') {
    parts.push(`AI点 ${u.remaining_credits}`);
  }
  if (parts.length > 0) return parts.join(' · ');
  if (typeof u.tier === 'string' && u.tier) return `${u.tier}（无限流窗口）`;
  return '已核验';
}

export interface ExtTabInfo {
  tab_id: number;
  url: string;
  title: string;
  model: string;
  busy: boolean;
  connection_id?: string;
  client_id?: string;
  browser_label?: string;
  site_id?: string;
  queue_depth?: number;
}

export function getExtTabKey(tab: Pick<ExtTabInfo, 'tab_id' | 'connection_id'>): string {
  const cid = (tab.connection_id || '').trim();
  return cid ? `${cid}:${tab.tab_id}` : String(tab.tab_id);
}

export function buildExtTabQuery(tab?: Pick<ExtTabInfo, 'connection_id'> | null): string {
  const cid = (tab?.connection_id || '').trim();
  return cid ? `?conn_id=${encodeURIComponent(cid)}` : '';
}

export function buildExtTabModelId(tab: Pick<ExtTabInfo, 'tab_id' | 'connection_id'>): string {
  const cid = (tab.connection_id || '').trim();
  return cid ? `gemini-ext-tab-${cid}:${tab.tab_id}` : `gemini-ext-tab-${tab.tab_id}`;
}

export function findExtTabByKey(tabs: ExtTabInfo[], key: string | null | undefined): ExtTabInfo | null {
  if (!key) return null;
  const exact = tabs.find((t) => getExtTabKey(t) === key);
  if (exact) return exact;
  const num = Number(key);
  if (Number.isFinite(num)) {
    return tabs.find((t) => t.tab_id === num) || null;
  }
  return null;
}

export interface ToApiEndpoints {
  unified: string;
  chrome: string;
  sidecar: string;
}

export interface GeminiWebStatus {
  installed: boolean;
  running: boolean;
  managed_by_sidecar: boolean;
  mode: string;
  backend_mode?: 'sidecar' | 'extension';
  listen_port?: string;
  extension_connected?: boolean;
  extension_tab_count?: number;
  extension_tabs?: ExtTabInfo[];
  extension_token?: string;
  extension_ws_url?: string;
  sidecar_running?: boolean;
  sidecar_reachable?: boolean;
  sidecar_total_models?: number;
  sidecar_available_models?: number;
  sidecar_last_error?: string | null;
  to_api_enabled?: boolean;
  to_api_key?: string;
  to_api_allow_loopback_no_auth?: boolean;
  to_api_session_mode?: 'stateless' | 'sticky' | 'inherit' | string;
  to_api_endpoints?: ToApiEndpoints;
  base_url: string;
  admin_ui_url: string;
  bridge_base_path: string;
  bin_path: string | null;
  configured_bin_path: string;
  auth_dir: string;
  port: number;
  external_url: string;
  default_model: string;
  default_thinking_level: string;
  context_limit: number | null;
  continue_session: boolean;
  auto_start: boolean;
  cdp_address: string;
  timeout_secs: number;
  pid: number | null;
  reachable: boolean;
  total_models: number;
  available_models: number;
  unavailable_models: number;
  last_error: string | null;
}

export interface GeminiWebModel {
  id: string;
  display_name: string;
  thinking_levels: string[];
  input_modalities: string[];
  context_window: number | null;
  max_tokens: number | null;
  available_account_count: number | null;
}

export interface GeminiWebCatalog {
  models: GeminiWebModel[];
  unavailable: string[];
  excluded_by_limit: string[];
}

export interface BridgeAccountItem {
  account_id: string;
  email?: string;
  tier?: string;
  state: string;
  enabled?: boolean;
  models?: string[];
  error?: string;
  usage?: Record<string, unknown> | null;
}

export interface BridgeGemItem {
  id: string;
  display_name: string;
  gem_id?: string;
  kind: 'gem' | 'deep_research';
  predefined?: boolean;
  account_id: string;
}

export interface ExtChatAttachment {
  name: string;
  mime_type: string;
  data_base64: string;
}

export interface AsyncQueueTaskItem {
  id: string;
  promptPreview: string;
  targetLabel: string;
  tabId: number | null;
  status: 'queued' | 'sending' | 'sent' | 'error' | 'cancelled';
  createdAt: string;
  error?: string;
}

export const THINKING_OPTIONS = [
  { value: '', label: '默认（跟随模型）' },
  { value: 'off', label: 'off' },
  { value: 'minimal', label: 'minimal' },
  { value: 'low', label: 'low' },
  { value: 'medium', label: 'medium' },
  { value: 'high', label: 'high' },
  { value: 'max', label: 'max' },
];
