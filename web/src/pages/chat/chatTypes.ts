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
  createdAt?: string;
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
  botId?: string;
  presetId?: string;
  temperature?: number;
  pinned?: boolean;
  sessionKey: string;
  threadId: string;
  updatedAt: string;
  messages: ChatTurnMessage[];
}

export interface AssistantPreset {
  id: string;
  name: string;
  badge: string;
  description: string;
  defaultMode: 'ask' | 'agent';
  temperature: number;
  systemPrompt: string;
}

export interface SlashCommandItem {
  command: string;
  label: string;
  description: string;
  mode?: 'ask' | 'agent';
  template: string;
  action?: 'clear' | 'new';
}

const STORAGE_KEY = 'mcp_box_chat_sessions_v1';
export const MAX_STORED_SESSIONS = 50;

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

export function exportSessionMarkdown(session: {
  title: string;
  workspace: string;
  model: string;
  messages: ChatTurnMessage[];
}): string {
  const header = [
    `# ${session.title || 'AI 对话记录'}`,
    '',
    `- 工作区：\`${session.workspace || '未指定'}\``,
    `- 模型：\`${session.model || '默认'}\``,
    `- 导出时间：${new Date().toLocaleString()}`,
    '',
    '---',
    '',
  ].join('\n');

  const body = session.messages
    .map((m) => {
      const who = m.role === 'user' ? 'User' : m.model || 'Assistant';
      const parts: string[] = [`### ${who}`];
      if (m.reasoning) {
        parts.push(`<details>\n<summary>思考过程</summary>\n\n${m.reasoning}\n\n</details>`);
      }
      if (m.executed_tools && m.executed_tools.length > 0) {
        const toolLines = m.executed_tools.map(
          (t) => `- \`${t.tool_name}\`: ${t.arguments || '{}'}`
        );
        parts.push(`**调用工具**\n${toolLines.join('\n')}`);
      }
      if (m.content) {
        parts.push(m.content);
      }
      return parts.join('\n\n');
    })
    .join('\n\n---\n\n');

  return header + body + '\n';
}

export function triggerTextDownload(filename: string, content: string, mime = 'text/markdown;charset=utf-8') {
  const blob = new Blob([content], { type: mime });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  URL.revokeObjectURL(url);
}

export const ASSISTANT_PRESETS: AssistantPreset[] = [
  {
    id: 'general',
    name: '默认全能助手',
    badge: '默认',
    description: '平衡准确性与效率，适合日常问答、代码编写与项目协作',
    defaultMode: 'agent',
    temperature: 0.4,
    systemPrompt: '',
  },
  {
    id: 'architect',
    name: '架构与代码评审',
    badge: '评审',
    description: '聚焦架构权衡、边界条件、性能瓶颈与可维护性建议',
    defaultMode: 'agent',
    temperature: 0.2,
    systemPrompt:
      '你是资深软件架构师与代码评审专家。回答时先给核心结论，再按「严重问题 / 风险点 / 重构建议」分层列出，尽量给出可直接落地的精确代码改动。',
  },
  {
    id: 'debugger',
    name: '排错与安全审计',
    badge: '排错',
    description: '定位根因、检查并发/路径/注入风险并给出最小修复方案',
    defaultMode: 'agent',
    temperature: 0.1,
    systemPrompt:
      '你是系统排错与安全审计工程师。遇到问题先核实真实代码与日志证据，区分根因与表象，排查并发竞态、路径穿越、权限边界与异常处理遗漏。',
  },
  {
    id: 'concise',
    name: '极简问答与翻译',
    badge: '精简',
    description: '直给答案、无废话，适合快速查阅、技术翻译与要点提炼',
    defaultMode: 'ask',
    temperature: 0.3,
    systemPrompt:
      '保持极度精炼、直奔主题。优先使用短句和清单给出结论，避免冗长寒暄和重复铺垫。',
  },
];

export const SLASH_COMMANDS: SlashCommandItem[] = [
  {
    command: '/review',
    label: '代码评审',
    description: '审查当前挂载文件或最近改动，指出 Bug、性能与安全隐患',
    mode: 'agent',
    template: '请对当前上下文涉及的代码做一次严格评审，按「缺陷 / 安全风险 / 可维护性建议」给出具体定位与改进方案：',
  },
  {
    command: '/explain',
    label: '深度解读',
    description: '梳理模块职责、调用链路和关键状态流转',
    mode: 'agent',
    template: '请结合真实代码，帮我梳理以下模块的核心架构、关键数据流与入口逻辑：',
  },
  {
    command: '/fix',
    label: '根因修复',
    description: '排查报错根因并提出最小化修复改动',
    mode: 'agent',
    template: '请先定位以下问题的根因，说明影响范围后再给出最小修复方案：',
  },
  {
    command: '/refactor',
    label: '结构重构',
    description: '拆解大文件、提炼复用组件并降低耦合度',
    mode: 'agent',
    template: '请评估当前代码的耦合与冗余点，提出清晰的分层重构方案并说明改动步骤：',
  },
  {
    command: '/test',
    label: '补齐测试',
    description: '围绕核心路径与边界异常设计并补充测试用例',
    mode: 'agent',
    template: '请针对当前模块梳理关键边界条件，并编写可直接运行的单元测试用例：',
  },
  {
    command: '/summary',
    label: '总结提炼',
    description: '将长文本、日志或代码逻辑压缩为要点摘要',
    mode: 'ask',
    template: '请帮我把以下内容提炼为结构化要点（背景 / 关键结论 / 下一步行动）：',
  },
  {
    command: '/new',
    label: '新建对话',
    description: '立即开启一个空白新会话',
    template: '',
    action: 'new',
  },
];

export const QUICK_PROMPTS: {
  key: string;
  title: string;
  description: string;
  mode: 'ask' | 'agent';
  prompt: string;
}[] = [
  {
    key: 'structure',
    title: '梳理项目结构与核心模块',
    description: '自动扫描目录树与入口文件，快速上手当前工作区',
    mode: 'agent',
    prompt: '请先查看当前项目空间的目录结构，帮我简要梳理核心模块和入口文件。',
  },
  {
    key: 'tasks',
    title: '查看待办任务并给优先级建议',
    description: '读取工作区任务列表，规划下一步实现顺序',
    mode: 'agent',
    prompt: '请列出当前项目空间里状态为 todo 或 in_progress 的任务，并给出优先级建议。',
  },
  {
    key: 'risks',
    title: '排查最近改动与潜在风险',
    description: '检查配置文件与关键模块，识别安全与稳定性隐患',
    mode: 'agent',
    prompt: '请检查当前项目最近的改动或常见配置，帮我指出可能存在的风险点。',
  },
  {
    key: 'design',
    title: '架构方案与权衡讨论',
    description: 'Ask 纯问答模式，快速碰撞新功能设计思路',
    mode: 'ask',
    prompt: '我想给当前项目加一个新功能，请先和我讨论架构方案和权衡点。',
  },
];
