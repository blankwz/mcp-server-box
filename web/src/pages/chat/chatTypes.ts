export interface MagpieModelItem {
  id: string;
  display_name?: string;
  magpie_label?: string;
}

export interface CliProviderItem {
  id: string;
  bin: string;
  label: string;
  installed: boolean;
  path?: string | null;
  login_command: string;
}

export interface ChatProvidersResp {
  magpie_enabled: boolean;
  magpie_ok: boolean;
  magpie_error?: string | null;
  base_url: string;
  default_model: string;
  custom_instructions: string;
  models: MagpieModelItem[];
  cli_providers: CliProviderItem[];
}

export interface ExecutedToolItem {
  tool_name: string;
  arguments: string;
  preview: string;
  auto_approved?: boolean;
}

export interface PendingApproval {
  tool_call_id: string;
  tool_name: string;
  arguments: string;
  risk_note: string;
}

export interface ChatTurnMessage {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  reasoning?: string;
  mode?: 'ask' | 'agent';
  model?: string;
  mentions?: { files: string[]; task_ids: string[] };
  executed_tools?: ExecutedToolItem[];
  pending_mode_upgrade?: { reason: string; original_prompt: string };
  pending_approval?: PendingApproval;
  usage?: {
    all_tokens?: number;
    hit_rate?: number | null;
    cost_usd?: number;
    duration_ms?: number;
  };
}

export interface StoredChatSession {
  id: string;
  title: string;
  workspace: string;
  mode: 'ask' | 'agent';
  model: string;
  sessionKey: string;
  threadId: string;
  updatedAt: string;
  messages: ChatTurnMessage[];
}

const STORAGE_KEY = 'mcp_box_chat_sessions_v1';
export const MAX_STORED_SESSIONS = 30;

export function loadStoredSessions(): StoredChatSession[] {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

export function saveStoredSessions(list: StoredChatSession[]) {
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(list.slice(0, MAX_STORED_SESSIONS)));
  } catch {
    // ignore quota errors
  }
}

export function fmtTokens(n?: number): string {
  if (!n || n <= 0) return '0';
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return String(n);
}

export const QUICK_PROMPTS: { title: string; mode: 'ask' | 'agent'; prompt: string }[] = [
  {
    title: '梳理项目结构与核心模块',
    mode: 'agent',
    prompt: '请先查看当前项目空间的目录结构，帮我简要梳理核心模块和入口文件。',
  },
  {
    title: '查看待办任务并给实现建议',
    mode: 'agent',
    prompt: '请列出当前项目空间里状态为 todo 或 in_progress 的任务，并给出优先级建议。',
  },
  {
    title: '排查最近错误与潜在风险',
    mode: 'agent',
    prompt: '请检查当前项目最近的改动或常见配置，帮我指出可能存在的风险点。',
  },
  {
    title: '纯问答：设计方案讨论',
    mode: 'ask',
    prompt: '我想给当前项目加一个新功能，请先和我讨论架构方案和权衡点。',
  },
];
