import type { AuditRecord, PolicyProfile, WorkspaceItem } from '../api';

export const POLICY_FRIENDLY_NAME: Record<string, string> = {
  low: '只看',
  medium: '可修改',
  full: '完全控制',
};

export const POLICY_FRIENDLY_DESC: Record<string, string> = {
  low: '只能查看代码、搜索文件和排查系统，不能修改文件或运行命令',
  medium: '可以查看并修改标记为「可修改」的文件夹（改动自动留档可撤销），并可按需开启常用命令',
  full: '拥有完整开发与运维能力，包括持久终端、后台程序与桌面控制',
};

export function getPolicyDisplayName(policyId: string, fallbackName?: string): string {
  return POLICY_FRIENDLY_NAME[policyId] || fallbackName || policyId;
}

export function getPolicyBadgeColor(levelOrId: string): string {
  if (levelOrId === 'low') return 'green';
  if (levelOrId === 'medium') return 'orange';
  if (levelOrId === 'full') return 'red';
  return 'geekblue';
}

const READ_TOOLS = [
  'workspace_list',
  'fs_tree',
  'fs_read',
  'fs_read_batch',
  'fs_read_image',
  'fs_search',
  'fs_batch_search',
  'fs_quick_outline',
];

const WRITE_TOOLS = ['fs_patch', 'fs_write', 'fs_delete', 'fs_move', 'fs_apply_edits'];

const EXEC_TOOLS = ['shell_exec', 'proc_start', 'term_open', 'term_send'];

export interface AccessDecision {
  allowed: boolean;
  reason?: string;
  fixType?: 'enable_global' | 'enable_folder_rw' | 'open_policy_write' | 'open_policy_exec' | 'add_cmd';
  fixLabel?: string;
}

export function computeFolderAccess(
  globalMode: 'readonly' | 'readwrite',
  folder: WorkspaceItem,
  policy: PolicyProfile | undefined
): { view: AccessDecision; edit: AccessDecision; exec: AccessDecision } {
  const hasRead = policy ? READ_TOOLS.some((t) => policy.enabled_tools?.[t]) : true;
  const hasWrite = policy ? WRITE_TOOLS.some((t) => policy.enabled_tools?.[t]) : false;
  const hasExec = policy ? EXEC_TOOLS.some((t) => policy.enabled_tools?.[t]) : false;
  const hasCommands =
    !!policy && ((policy.shell_whitelist?.length || 0) > 0 || (policy.proc_whitelist?.length || 0) > 0);
  const policyLabel = policy ? getPolicyDisplayName(policy.id, policy.name) : '未指定';

  const view: AccessDecision = hasRead
    ? { allowed: true }
    : {
        allowed: false,
        reason: `权限方案「${policyLabel}」未开启查看代码能力`,
        fixType: 'open_policy_write',
        fixLabel: '去权限方案开启',
      };

  let edit: AccessDecision;
  if (globalMode !== 'readwrite') {
    edit = {
      allowed: false,
      reason: '总开关「允许 AI 修改」已关闭',
      fixType: 'enable_global',
      fixLabel: '立即打开',
    };
  } else if (folder.permission !== 'RW') {
    edit = {
      allowed: false,
      reason: `文件夹 ${folder.name} 当前是只读`,
      fixType: 'enable_folder_rw',
      fixLabel: '改为可修改',
    };
  } else if (!hasWrite) {
    edit = {
      allowed: false,
      reason: `权限方案「${policyLabel}」不包含修改文件能力`,
      fixType: 'open_policy_write',
      fixLabel: '去调整权限方案',
    };
  } else {
    edit = { allowed: true };
  }

  let exec: AccessDecision;
  if (globalMode !== 'readwrite') {
    exec = {
      allowed: false,
      reason: '总开关「允许 AI 修改」已关闭',
      fixType: 'enable_global',
      fixLabel: '立即打开',
    };
  } else if (!hasExec) {
    exec = {
      allowed: false,
      reason: `权限方案「${policyLabel}」未开启运行命令能力`,
      fixType: 'open_policy_exec',
      fixLabel: '去开启运行命令',
    };
  } else if (!hasCommands) {
    exec = {
      allowed: false,
      reason: '允许运行的命令列表为空',
      fixType: 'add_cmd',
      fixLabel: '去添加允许的命令',
    };
  } else {
    exec = { allowed: true };
  }

  return { view, edit, exec };
}

export const TOOL_VERB_MAP: Record<string, { verb: string; category: 'read' | 'write' | 'exec' | 'system' }> = {
  workspace_list: { verb: '查看了项目列表', category: 'read' },
  fs_tree: { verb: '浏览了目录结构', category: 'read' },
  fs_read: { verb: '读取了', category: 'read' },
  fs_read_batch: { verb: '批量读取了文件', category: 'read' },
  fs_read_image: { verb: '查看了图片', category: 'read' },
  fs_search: { verb: '搜索了', category: 'read' },
  fs_batch_search: { verb: '批量搜索了代码', category: 'read' },
  fs_quick_outline: { verb: '提取了代码大纲', category: 'read' },
  fs_patch: { verb: '修改了', category: 'write' },
  fs_write: { verb: '写入了', category: 'write' },
  fs_delete: { verb: '删除了', category: 'write' },
  fs_move: { verb: '移动了', category: 'write' },
  fs_apply_edits: { verb: '批量修改了', category: 'write' },
  env_runtime: { verb: '检查了运行环境', category: 'read' },
  env_vars: { verb: '查看了环境变量', category: 'read' },
  env_ports: { verb: '查看了监听端口', category: 'read' },
  sys_overview: { verb: '查看了系统资源', category: 'read' },
  sys_processes: { verb: '查看了系统进程', category: 'read' },
  sys_log_tail: { verb: '查看了日志', category: 'read' },
  local_http_probe: { verb: '探测了本机接口', category: 'read' },
  net_probe: { verb: '探测了网络连通性', category: 'read' },
  term_open: { verb: '打开了终端', category: 'exec' },
  term_send: { verb: '在终端运行了', category: 'exec' },
  term_close: { verb: '关闭了终端', category: 'exec' },
  desktop_windows: { verb: '查看了桌面窗口', category: 'read' },
  desktop_screenshot: { verb: '截取了屏幕画面', category: 'read' },
  desktop_clipboard: { verb: '访问了剪贴板', category: 'write' },
  desktop_open: { verb: '打开了', category: 'exec' },
  desktop_close_window: { verb: '关闭了窗口', category: 'exec' },
  desktop_ui_tree: { verb: '读取了窗口控件树', category: 'read' },
  desktop_ui_act: { verb: '后台操作了界面控件', category: 'write' },
  desktop_input: { verb: '执行了桌面键鼠指令', category: 'exec' },
  shell_exec: { verb: '运行了命令', category: 'exec' },
  proc_start: { verb: '启动了后台程序', category: 'exec' },
  proc_logs: { verb: '查看了后台程序日志', category: 'read' },
  proc_stop: { verb: '停止了后台程序', category: 'exec' },
  mcp_http_auth: { verb: '进行了连接校验', category: 'system' },
  admin_purge_logs: { verb: '清理了活动记录', category: 'system' },
  doctor_probe: { verb: '执行了健康自检', category: 'system' },
};

export function extractTargetFromArgs(argsSummary: string): string {
  const trimmed = (argsSummary || '').trim();
  if (!trimmed || trimmed === '{}' || trimmed === '[]' || trimmed === 'null') return '';
  try {
    const parsed = JSON.parse(trimmed);
    if (parsed && typeof parsed === 'object' && Object.keys(parsed).length === 0) {
      return '';
    }
    const candidate =
      parsed.path ||
      parsed.rel_path ||
      parsed.file_path ||
      parsed.element_id ||
      parsed.window_title ||
      parsed.keys ||
      parsed.command ||
      parsed.cmd ||
      parsed.query ||
      parsed.pattern ||
      parsed.url ||
      parsed.target;
    if (typeof candidate === 'string' && candidate.trim()) {
      return candidate.trim();
    }
  } catch {
    // fallback to plain string parsing
  }
  const match = trimmed.match(/(?:path|file|command|cmd|query)\s*[:=]\s*["']?([^"',}\s]+)/i);
  if (match && match[1]) return match[1];
  return trimmed.length > 60 ? `${trimmed.slice(0, 60)}…` : trimmed;
}

export interface BlockedDiagnosis {
  headline: string;
  detail: string;
  actionType: 'enable_global' | 'enable_folder_rw' | 'open_policy_exec' | 'open_policy_write' | 'resume_ai';
  actionLabel: string;
  folderName?: string;
}

export function parseBlockedReason(record: AuditRecord): BlockedDiagnosis {
  const err = record.error_message || '';
  const lower = err.toLowerCase();

  if (lower.includes('kill_switch') || lower.includes('熔断')) {
    return {
      headline: '所有 AI 当前处于暂停状态',
      detail: err,
      actionType: 'resume_ai',
      actionLabel: '恢复所有 AI',
    };
  }
  if (lower.includes('readonly_mode') || lower.includes('只读模式') || lower.includes('readonly')) {
    if (record.workspace && (lower.includes('workspace') || lower.includes('ro') || lower.includes('工作空间'))) {
      return {
        headline: `文件夹 ${record.workspace} 当前是只读，不允许修改`,
        detail: err,
        actionType: 'enable_folder_rw',
        actionLabel: `把 ${record.workspace} 改为可修改`,
        folderName: record.workspace,
      };
    }
    return {
      headline: '左侧总开关「允许 AI 修改」已关闭',
      detail: err,
      actionType: 'enable_global',
      actionLabel: '立即打开总开关',
    };
  }
  if (lower.includes('interrupted_by_user')) {
    return {
      headline: '检测到你移动了鼠标或按下 Esc，已自动暂停桌面操控',
      detail: err,
      actionType: 'open_policy_write',
      actionLabel: '查看桌面策略',
    };
  }
  if (lower.includes('desktop_mode_denied')) {
    return {
      headline: '请求的操作超出了当前权限方案的桌面模式上限（Dry-run / Background / Drive）',
      detail: err,
      actionType: 'open_policy_write',
      actionLabel: '去权限方案调整模式上限',
    };
  }
  if (lower.includes('desktop_app_excluded') || lower.includes('desktop_app_not_allowed')) {
    return {
      headline: '目标窗口命中桌面隐私黑名单，或不在允许操作的应用白名单内',
      detail: err,
      actionType: 'open_policy_write',
      actionLabel: '去权限方案查看应用名单',
    };
  }
  if (lower.includes('sensitive_action_blocked')) {
    return {
      headline: '目标按钮或密码框命中敏感操作保护规则，需要你明确确认后才能继续',
      detail: err,
      actionType: 'open_policy_write',
      actionLabel: '查看敏感词规则',
    };
  }
  if (lower.includes('hotkey_blocked')) {
    return {
      headline: '该快捷键命中高危拦截规则（如 Alt+F4 / Win+L）',
      detail: err,
      actionType: 'open_policy_write',
      actionLabel: '查看快捷键拦截规则',
    };
  }
  if (lower.includes('raw_coordinates_denied')) {
    return {
      headline: '当前策略禁止裸像素坐标点击（默认仅允许按控件编号操作）',
      detail: err,
      actionType: 'open_policy_write',
      actionLabel: '查看桌面策略',
    };
  }
  if (lower.includes('upstream_policy_denied')) {
    return {
      headline: '当前权限方案未放行该上游 MCP 工具',
      detail: err,
      actionType: 'open_policy_write',
      actionLabel: '去权限方案配置上游授权',
    };
  }
  if (lower.includes('whitelist') || lower.includes('白名单') || lower.includes('command')) {
    return {
      headline: '该命令不在「允许运行的命令」列表里，或命中了安全拦截规则',
      detail: err,
      actionType: 'open_policy_exec',
      actionLabel: '去权限方案添加命令',
    };
  }
  if (lower.includes('policy') || lower.includes('tool') || lower.includes('策略') || lower.includes('disabled')) {
    return {
      headline: '当前连接使用的权限方案未开启此能力',
      detail: err,
      actionType: 'open_policy_write',
      actionLabel: '去权限方案开启',
    };
  }
  return {
    headline: err || '该操作触发了安全限制而被拦下',
    detail: err,
    actionType: 'open_policy_write',
    actionLabel: '查看权限方案',
  };
}
