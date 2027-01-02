import type { DesktopExecutionMode, DesktopPolicy, PolicyProfile, WorkspaceItem } from '../../api';

export type CapabilityGroupId = 'read' | 'write' | 'sys' | 'exec' | 'desktop';

export interface CapabilityToolItem {
  name: string;
  riskNote?: string;
}

export interface CapabilityGroupMeta {
  id: CapabilityGroupId;
  focusId: string;
  title: string;
  shortLabel: string;
  plainSummary: string;
  safetyNote: string;
  danger?: boolean;
  tools: CapabilityToolItem[];
}

export const CAPABILITY_GROUPS: CapabilityGroupMeta[] = [
  {
    id: 'read',
    focusId: 'policy-group-read',
    title: '查看代码与项目',
    shortLabel: '看代码',
    plainSummary: '浏览已授权文件夹目录、读取代码与图片、全文搜索及查看项目任务',
    safetyNote: '纯只读操作，不会修改任何文件；未添加到「项目」的文件夹 AI 看不见',
    tools: [
      { name: 'workspace_list' },
      { name: 'policy_self_inspect' },
      { name: 'skill_list' },
      { name: 'skill_read' },
      { name: 'model_list' },
      { name: 'session_list' },
      { name: 'task_list' },
      { name: 'task_get' },
      { name: 'worktree_list' },
      { name: 'fs_tree' },
      { name: 'fs_read' },
      { name: 'fs_read_batch' },
      { name: 'fs_read_image' },
      { name: 'fs_search' },
      { name: 'fs_batch_search' },
      { name: 'fs_quick_outline' },
    ],
  },
  {
    id: 'write',
    focusId: 'policy-group-write',
    title: '修改文件与管理任务',
    shortLabel: '改文件',
    plainSummary: '新建、修改、重命名或删除项目文件，创建任务与隔离开发分支（Worktree）',
    safetyNote: '每次改文件或删文件前系统自动留档备份，随时可在「活动记录」一键撤销恢复',
    danger: true,
    tools: [
      { name: 'fs_patch', riskNote: '增量修改文件内容，修改前自动留档可撤销' },
      { name: 'fs_write', riskNote: '新建或覆盖文件，写入前自动留档可撤销' },
      { name: 'fs_apply_edits', riskNote: '一次提交多处修改，支持整批一键撤销' },
      { name: 'fs_move', riskNote: '移动或重命名项目内的文件与目录' },
      { name: 'fs_delete', riskNote: '删除项目内文件，删除前自动备份可恢复' },
      { name: 'task_create', riskNote: '在项目 .mcp-server-box/tasks/ 下新建待办任务文件' },
      { name: 'task_update', riskNote: '更新项目任务进度状态与记录' },
      { name: 'worktree_create', riskNote: '创建独立 Git Worktree 隔离分支目录' },
      { name: 'worktree_remove', riskNote: '清理隔离 Worktree 目录（主工作区受保护）' },
      { name: 'worktree_finish', riskNote: '提交隔离分支改动并合并回主分支' },
      {
        name: 'model_ask',
        riskNote: '通过本机 Magpie 网关调用其他模型协同处理子任务（消耗对应模型配额）',
      },
    ],
  },
  {
    id: 'sys',
    focusId: 'policy-group-sys',
    title: '查看电脑状态与网络',
    shortLabel: '查系统',
    plainSummary: '查看 CPU/内存占用、端口监听、运行进程、日志末尾及本地服务连通性',
    safetyNote: '纯只读诊断，包含 KEY / TOKEN / PASSWORD 的环境变量会自动打码隐藏',
    tools: [
      { name: 'env_runtime' },
      { name: 'env_vars' },
      { name: 'env_ports' },
      { name: 'sys_overview' },
      { name: 'sys_processes' },
      { name: 'sys_log_tail' },
      { name: 'local_http_probe' },
      { name: 'net_probe' },
    ],
  },
  {
    id: 'exec',
    focusId: 'policy-group-exec',
    title: '运行命令、程序与服务',
    shortLabel: '跑命令',
    plainSummary: '在项目内执行开发命令、启动本地预览服务、拉起登记软件或启停登记的系统服务',
    safetyNote: '严格白名单制：只有在下方勾选/填入的命令、软件和服务才允许执行，其余一律拦截',
    danger: true,
    tools: [
      { name: 'shell_exec', riskNote: '在项目目录内运行下方「允许运行的命令」中的单次命令' },
      { name: 'proc_start', riskNote: '启动下方「允许常驻的后台服务」中的程序（如开发服务器）' },
      { name: 'proc_logs' },
      { name: 'proc_stop', riskNote: '停止由 AI 启动的托管后台程序' },
      { name: 'term_open', riskNote: '在项目目录打开持久交互终端会话' },
      { name: 'term_send', riskNote: '向持久终端发送命令输入' },
      { name: 'term_close' },
      { name: 'sys_service_control', riskNote: '查询或启停下方白名单内登记的本机系统服务' },
    ],
  },
  {
    id: 'desktop',
    focusId: 'policy-group-desktop',
    title: '看屏幕与操作电脑桌面',
    shortLabel: '控桌面',
    plainSummary: '查看已打开窗口、截取屏幕画面、读写剪贴板、打开指定桌面软件或辅助点击界面',
    safetyNote: '密码框与网银/支付窗口自动屏蔽；接管键鼠时你一动鼠标即自动暂停，双击 Esc 立即急停',
    danger: true,
    tools: [
      { name: 'desktop_windows' },
      { name: 'desktop_ui_tree' },
      { name: 'desktop_screenshot', riskNote: '让 AI 看到当前主屏幕画面（自动遮罩隐私黑名单窗口）' },
      { name: 'desktop_clipboard', riskNote: '读取或写入系统剪贴板纯文本' },
      { name: 'desktop_open', riskNote: '使用系统默认程序打开网页或已授权目录内文件' },
      { name: 'desktop_launch_app', riskNote: '按预设别名启动下方白名单内登记的本机桌面软件' },
      { name: 'desktop_close_window', riskNote: '关闭指定桌面窗口（系统关键进程受保护）' },
      { name: 'desktop_ui_act', riskNote: '后台通过无障碍接口点击控件，不抢占你的鼠标指针' },
      { name: 'desktop_input', riskNote: '前台移动鼠标与敲击键盘（双击 Esc 随时急停）' },
    ],
  },
];

export const TOTAL_CORE_TOOLS = CAPABILITY_GROUPS.reduce((sum, g) => sum + g.tools.length, 0);

export interface PolicySceneMeta {
  badge: string;
  recommended?: boolean;
  audience: string;
  tagline: string;
}

export const POLICY_SCENE_META: Record<string, PolicySceneMeta> = {
  low: {
    badge: '安全只读',
    audience: '适合代码审阅、查问题问答、初次试用的 AI',
    tagline: '只看不改：能读代码、搜文件、查端口，绝不改文件或跑命令',
  },
  medium: {
    badge: '日常开发推荐',
    recommended: true,
    audience: '适合 Claude Code、Cursor 等主力写代码工具',
    tagline: '安心写代码：能读写项目文件（可一键撤销），可按需开启常用开发命令',
  },
  full: {
    badge: '全能助理',
    audience: '适合高度信任的个人 Agent 与桌面代操作',
    tagline: '完整研发运维：开放文件读写、白名单命令、持久终端与受控桌面操作',
  },
};

export interface CapabilitySummaryItem {
  id: CapabilityGroupId;
  label: string;
  state: 'on' | 'partial' | 'off' | 'warn';
  statusText: string;
  enabledCount: number;
  totalCount: number;
}

export function summarizePolicyCapabilities(policy: PolicyProfile): CapabilitySummaryItem[] {
  const enabled = policy.enabled_tools || {};

  return CAPABILITY_GROUPS.map((group) => {
    const totalCount = group.tools.length;
    const enabledCount = group.tools.filter((t) => Boolean(enabled[t.name])).length;

    if (group.id === 'read' || group.id === 'sys') {
      if (enabledCount === 0) {
        return { id: group.id, label: group.shortLabel, state: 'off', statusText: '禁止', enabledCount, totalCount };
      }
      if (enabledCount === totalCount) {
        return { id: group.id, label: group.shortLabel, state: 'on', statusText: '允许', enabledCount, totalCount };
      }
      return {
        id: group.id,
        label: group.shortLabel,
        state: 'partial',
        statusText: `部分 (${enabledCount}/${totalCount})`,
        enabledCount,
        totalCount,
      };
    }

    if (group.id === 'write') {
      const fileWriteTools = ['fs_patch', 'fs_write', 'fs_apply_edits', 'fs_move', 'fs_delete'];
      const enabledFileWrites = fileWriteTools.filter((name) => Boolean(enabled[name])).length;
      if (enabledCount === 0) {
        return { id: group.id, label: group.shortLabel, state: 'off', statusText: '禁止修改', enabledCount, totalCount };
      }
      if (enabledFileWrites === fileWriteTools.length && enabledCount === totalCount) {
        return {
          id: group.id,
          label: group.shortLabel,
          state: 'on',
          statusText: '允许（可撤销）',
          enabledCount,
          totalCount,
        };
      }
      if (enabledFileWrites > 0) {
        return {
          id: group.id,
          label: group.shortLabel,
          state: 'partial',
          statusText: '允许部分改写',
          enabledCount,
          totalCount,
        };
      }
      return {
        id: group.id,
        label: group.shortLabel,
        state: 'partial',
        statusText: '仅任务/辅助',
        enabledCount,
        totalCount,
      };
    }

    if (group.id === 'exec') {
      const canRunShell = Boolean(enabled.shell_exec || enabled.term_open || enabled.term_send);
      const canRunProc = Boolean(enabled.proc_start);
      const canRunSvc = Boolean(enabled.sys_service_control);
      if (enabledCount === 0 || (!canRunShell && !canRunProc && !canRunSvc)) {
        return { id: group.id, label: group.shortLabel, state: 'off', statusText: '禁止运行', enabledCount, totalCount };
      }
      const shellCount = policy.shell_whitelist?.length || 0;
      const procCount = policy.proc_whitelist?.length || 0;
      const svcCount = policy.allowed_services?.length || 0;
      const totalAllowed = shellCount + procCount + svcCount;
      if (totalAllowed === 0) {
        return {
          id: group.id,
          label: group.shortLabel,
          state: 'warn',
          statusText: '未配允许名单',
          enabledCount,
          totalCount,
        };
      }
      return {
        id: group.id,
        label: group.shortLabel,
        state: enabledCount === totalCount ? 'on' : 'partial',
        statusText: shellCount > 0 ? `白名单 (${shellCount} 命令)` : `仅白名单 (${totalAllowed} 项)`,
        enabledCount,
        totalCount,
      };
    }

    // desktop
    if (enabledCount === 0) {
      return { id: 'desktop', label: group.shortLabel, state: 'off', statusText: '禁止', enabledCount, totalCount };
    }
    const activeNonReadonly = [
      'desktop_screenshot',
      'desktop_clipboard',
      'desktop_open',
      'desktop_launch_app',
      'desktop_close_window',
      'desktop_ui_act',
      'desktop_input',
    ].filter((name) => Boolean(enabled[name]));

    if (activeNonReadonly.length === 0) {
      return {
        id: 'desktop',
        label: group.shortLabel,
        state: 'off',
        statusText: '仅查窗口名',
        enabledCount,
        totalCount,
      };
    }

    const maxMode: DesktopExecutionMode = policy.desktop_policy?.max_mode || 'dry_run';
    if (maxMode === 'dry_run') {
      return {
        id: 'desktop',
        label: group.shortLabel,
        state: 'partial',
        statusText: enabled.desktop_screenshot ? '仅看屏/预演' : '仅预演不点击',
        enabledCount,
        totalCount,
      };
    }
    if (enabled.desktop_input && maxMode === 'drive') {
      return {
        id: 'desktop',
        label: group.shortLabel,
        state: 'on',
        statusText: '可键鼠操作',
        enabledCount,
        totalCount,
      };
    }
    if (enabled.desktop_ui_act) {
      return {
        id: 'desktop',
        label: group.shortLabel,
        state: 'partial',
        statusText: '后台静默点击',
        enabledCount,
        totalCount,
      };
    }
    return {
      id: 'desktop',
      label: group.shortLabel,
      state: 'partial',
      statusText: '受限桌面辅助',
      enabledCount,
      totalCount,
    };
  });
}

export const COMMAND_PRESET_GROUPS: {
  category: string;
  commands: { cmd: string; hint: string }[];
}[] = [
  {
    category: '前端与通用',
    commands: [
      { cmd: 'git', hint: 'Git 版本查看与提交' },
      { cmd: 'npm', hint: 'Node 包与脚本执行' },
      { cmd: 'npx', hint: 'TypeScript / Vite / 测试工具' },
      { cmd: 'pnpm', hint: 'pnpm 包管理与脚本' },
      { cmd: 'yarn', hint: 'Yarn 包管理' },
      { cmd: 'node', hint: '运行 Node.js 脚本' },
    ],
  },
  {
    category: '后端与编译',
    commands: [
      { cmd: 'python', hint: '运行 Python 脚本' },
      { cmd: 'python3', hint: 'Python 3 命令' },
      { cmd: 'pytest', hint: 'Python 单元测试' },
      { cmd: 'cargo', hint: 'Rust 编译与测试' },
      { cmd: 'go', hint: 'Go 编译与测试' },
    ],
  },
  {
    category: '网络与本机诊断',
    commands: [
      { cmd: 'ping', hint: '测试网络连通延迟' },
      { cmd: 'nslookup', hint: '测试域名解析' },
      { cmd: 'where', hint: '查找本机命令安装位置' },
    ],
  },
];

export const COMMON_DEV_COMMANDS = [
  'git',
  'cargo',
  'pytest',
  'npm',
  'npx',
  'node',
  'python',
  'python3',
  'go',
];

export const PROC_PRESET_COMMANDS: { cmd: string; hint: string }[] = [
  { cmd: 'npm', hint: '如 npm run dev' },
  { cmd: 'pnpm', hint: '如 pnpm dev' },
  { cmd: 'node', hint: 'Node 常驻服务' },
  { cmd: 'python', hint: 'Python 服务' },
  { cmd: 'uvicorn', hint: 'FastAPI 服务' },
  { cmd: 'cargo', hint: 'Rust 后台运行' },
  { cmd: 'go', hint: 'Go 后台服务' },
];

const RUST_READONLY_TOOLS = [
  'workspace_list',
  'policy_self_inspect',
  'skill_list',
  'skill_read',
  'agent_log',
  'model_list',
  'session_list',
  'task_list',
  'task_get',
  'worktree_list',
  'fs_tree',
  'fs_read',
  'fs_read_batch',
  'fs_read_image',
  'fs_create_transfer_url',
  'fs_search',
  'fs_find_files',
  'fs_batch_search',
  'fs_quick_outline',
  'env_runtime',
  'env_vars',
  'env_ports',
  'sys_overview',
  'sys_processes',
  'sys_log_tail',
  'local_http_probe',
  'net_probe',
  'desktop_windows',
  'desktop_ui_tree',
  'preview_list',
  'ask_user_status',
  'ask_user_list',
  'patrol_heartbeat',
  'worker_status',
  'worker_list',
  'run_timeline',
  'bot_templates',
  'bot_list',
  'bot_heartbeat',
  'gemini_api_status',
  'gemini_web_status',
  'gemini_web_models',
  'term_list',
  'search_start',
  'search_next',
  'search_stop',
  'audit_recent_activity',
  'audit_usage_stats',
  'device_list',
  'device_ping',
];

const RUST_MEDIUM_TOOLS = [
  'batch_pipeline',
  'model_ask',
  'ask_user',
  'preview_expose_port',
  'preview_revoke',
  'task_create',
  'task_update',
  'worktree_create',
  'worktree_remove',
  'worktree_finish',
  'fs_patch',
  'fs_write',
  'fs_write_binary',
  'fs_extract_zip',
  'fs_delete',
  'fs_move',
  'fs_apply_edits',
  'desktop_screenshot',
  'desktop_clipboard',
  'desktop_ui_act',
  'patrol_card_upsert',
  'patrol_directive_create',
  'patrol_directive_ack',
  'fs_rollback_batch',
  'fs_undo_edit',
  'expose_manage',
  'bot_create',
  'bot_delete',
  'bot_record_run',
  'bot_delegate',
  'bot_schedule_sync',
  'gemini_api_run',
  'gemini_web_chat',
  'gemini_web_keepalive',
];

const RUST_EXEC_TOOLS = [
  'shell_exec',
  'run_checks',
  'proc_start',
  'proc_logs',
  'proc_stop',
  'term_open',
  'term_send',
  'term_close',
  'desktop_open',
  'desktop_launch_app',
  'desktop_close_window',
  'desktop_input',
  'sys_service_control',
  'worker_dispatch',
  'device_shutdown',
];

export function buildDefaultDesktopPolicy(level: string): DesktopPolicy {
  const max_mode: DesktopExecutionMode =
    level === 'full' ? 'drive' : level === 'medium' ? 'background' : 'dry_run';
  return {
    max_mode,
    allowed_apps: [],
    excluded_apps: [
      '1password',
      'keepass',
      'bitwarden',
      'enpass',
      'dashlane',
      'lastpass',
      'windows security',
      'mcp-server-box',
    ],
    redact_passwords: true,
    allow_raw_coordinates: false,
    blocked_hotkeys: ['alt+f4', 'win+l', 'ctrl+alt+del', 'ctrl+shift+esc'],
    sensitive_action_keywords: [
      'delete',
      'remove',
      'pay',
      'purchase',
      'transfer',
      'confirm send',
      '删除',
      '清空',
      '支付',
      '付款',
      '转账',
      '确认发送',
    ],
  };
}

export function buildRecommendedPolicyReset(current: PolicyProfile): PolicyProfile {
  const level =
    current.id === 'full' || current.level === 'full'
      ? 'full'
      : current.id === 'medium' || current.level === 'medium'
        ? 'medium'
        : 'low';

  const allowMedium = level === 'medium' || level === 'full';
  const allowExec = level === 'full';

  const nextTools: Record<string, boolean> = { ...current.enabled_tools };
  for (const t of RUST_READONLY_TOOLS) nextTools[t] = true;
  for (const t of RUST_MEDIUM_TOOLS) nextTools[t] = allowMedium;
  for (const t of RUST_EXEC_TOOLS) nextTools[t] = allowExec;

  const shellWhitelist =
    level === 'full'
      ? [...COMMON_DEV_COMMANDS, 'where', 'ping', 'nslookup']
      : level === 'medium'
        ? [...COMMON_DEV_COMMANDS]
        : [];

  const procWhitelist =
    level === 'full'
      ? ['uvicorn', 'npm', 'node', 'python', 'python3', 'cargo', 'go']
      : [];

  const defaultUpstreamMode =
    level === 'full' ? 'allow_all' : level === 'medium' ? 'readonly_only' : 'deny_all';

  return {
    ...current,
    enabled_tools: nextTools,
    shell_whitelist: shellWhitelist,
    proc_whitelist: procWhitelist,
    desktop_policy: {
      ...buildDefaultDesktopPolicy(level),
      ...(current.desktop_policy ? { excluded_apps: current.desktop_policy.excluded_apps } : {}),
    },
    default_upstream_mode: defaultUpstreamMode,
  };
}

export type SimScenarioId = 'read_code' | 'edit_file' | 'run_cmd' | 'control_desktop';

export type SimFixAction =
  | 'resume_ai'
  | 'enable_global'
  | 'go_folders'
  | 'enable_read'
  | 'enable_write'
  | 'enable_exec_with_cmds'
  | 'add_common_cmds'
  | 'enable_desktop_bg';

export interface SimGateResult {
  step: string;
  label: string;
  passed: boolean;
  note: string;
}

export interface SimCheckResult {
  allowed: boolean;
  headline: string;
  gates: SimGateResult[];
  fixAction?: SimFixAction;
  fixLabel?: string;
}

export function simulatePermissionCheck(params: {
  scenario: SimScenarioId;
  paused: boolean;
  globalMode: 'readonly' | 'readwrite';
  workspaces: WorkspaceItem[];
  policy: PolicyProfile;
  policyLabel: string;
}): SimCheckResult {
  const { scenario, paused, globalMode, workspaces, policy, policyLabel } = params;
  const enabled = policy.enabled_tools || {};
  const totalFolders = workspaces.length;
  const rwFolders = workspaces.filter((w) => w.permission === 'RW').length;

  if (paused) {
    return {
      allowed: false,
      headline: '当前所有 AI 已被紧急暂停，任何调用都会被拦截',
      gates: [
        { step: '总开关', label: 'AI 运行状态', passed: false, note: '处于暂停中' },
      ],
      fixAction: 'resume_ai',
      fixLabel: '立即恢复 AI 运行',
    };
  }

  if (scenario === 'read_code') {
    const hasFolders = totalFolders > 0;
    const hasRead = ['workspace_list', 'fs_tree', 'fs_read', 'fs_search'].some((t) =>
      Boolean(enabled[t])
    );
    const gates: SimGateResult[] = [
      {
        step: '第 1 关 · 总开关',
        label: '只读操作不受总闸限制',
        passed: true,
        note: globalMode === 'readwrite' ? '允许修改已开' : '全局只读下也可看代码',
      },
      {
        step: '第 2 关 · 项目文件夹',
        label: hasFolders ? `已开放 ${totalFolders} 个项目` : '尚未添加任何项目文件夹',
        passed: hasFolders,
        note: hasFolders ? '可读全部已添加目录' : '未添加目录 AI 看不见',
      },
      {
        step: `第 3 关 ·「${policyLabel}」方案`,
        label: hasRead ? '已开启「查看代码与项目」' : '未开启「查看代码与项目」',
        passed: hasRead,
        note: hasRead ? '允许浏览与搜索' : '本方案关闭了读代码工具',
      },
    ];
    if (!hasFolders) {
      return {
        allowed: false,
        headline: '会被拦下：你还没有在「项目」中添加任何允许 AI 查看的文件夹',
        gates,
        fixAction: 'go_folders',
        fixLabel: '去添加项目文件夹',
      };
    }
    if (!hasRead) {
      return {
        allowed: false,
        headline: `会被拦下：当前方案「${policyLabel}」关闭了查看代码能力`,
        gates,
        fixAction: 'enable_read',
        fixLabel: '一键开启查看代码',
      };
    }
    return {
      allowed: true,
      headline: `可以通过：使用「${policyLabel}」方案的 AI 能正常浏览和搜索这 ${totalFolders} 个项目`,
      gates,
    };
  }

  if (scenario === 'edit_file') {
    const globalOk = globalMode === 'readwrite';
    const folderOk = rwFolders > 0;
    const hasWrite = ['fs_patch', 'fs_write', 'fs_apply_edits'].some((t) => Boolean(enabled[t]));
    const gates: SimGateResult[] = [
      {
        step: '第 1 关 · 左下角总开关',
        label: globalOk ? '「允许 AI 修改」已开启' : '「允许 AI 修改」已关闭',
        passed: globalOk,
        note: globalOk ? '已放行写操作' : '总闸关闭时禁止一切改写',
      },
      {
        step: '第 2 关 · 项目文件夹',
        label: folderOk
          ? `有 ${rwFolders} 个文件夹设为「可修改」`
          : totalFolders === 0
            ? '尚未添加项目文件夹'
            : `全部 ${totalFolders} 个文件夹均为「只读」`,
        passed: folderOk,
        note: folderOk ? '仅可改动「可修改」目录' : '没有可写入的目标目录',
      },
      {
        step: `第 3 关 ·「${policyLabel}」方案`,
        label: hasWrite ? '已开启「修改文件」能力' : '未开启「修改文件」能力',
        passed: hasWrite,
        note: hasWrite ? '修改前自动留档可撤销' : '本方案禁止改写文件',
      },
    ];
    if (!globalOk) {
      return {
        allowed: false,
        headline: '会被拦下：左下角总开关「允许 AI 修改」当前关闭，所有方案都无法改文件',
        gates,
        fixAction: 'enable_global',
        fixLabel: '立即开启「允许 AI 修改」',
      };
    }
    if (!folderOk) {
      return {
        allowed: false,
        headline:
          totalFolders === 0
            ? '会被拦下：尚未添加任何项目文件夹'
            : '会被拦下：当前所有项目文件夹都是「只读」，需在「项目」中把目标文件夹设为可修改',
        gates,
        fixAction: 'go_folders',
        fixLabel: '去「项目」设置文件夹权限',
      };
    }
    if (!hasWrite) {
      return {
        allowed: false,
        headline: `会被拦下：当前方案「${policyLabel}」未开启修改文件能力`,
        gates,
        fixAction: 'enable_write',
        fixLabel: '在本方案开启「修改文件」',
      };
    }
    return {
      allowed: true,
      headline: `可以通过：AI 可在 ${rwFolders} 个「可修改」项目中改写文件（每次修改均可一键撤销）`,
      gates,
    };
  }

  if (scenario === 'run_cmd') {
    const globalOk = globalMode === 'readwrite';
    const folderOk = totalFolders > 0;
    const hasShellTool = Boolean(enabled.shell_exec || enabled.term_open || enabled.term_send);
    const cmdList = policy.shell_whitelist || [];
    const whitelistOk = cmdList.length > 0;
    const policyOk = hasShellTool && whitelistOk;

    const gates: SimGateResult[] = [
      {
        step: '第 1 关 · 左下角总开关',
        label: globalOk ? '「允许 AI 修改」已开启' : '「允许 AI 修改」已关闭',
        passed: globalOk,
        note: globalOk ? '已放行命令执行' : '总闸关闭时禁止跑任何命令',
      },
      {
        step: '第 2 关 · 项目文件夹',
        label: folderOk ? `可在已添加的 ${totalFolders} 个项目目录内执行` : '尚未添加项目文件夹',
        passed: folderOk,
        note: folderOk ? '命令被限制在项目目录内' : '需先添加项目目录',
      },
      {
        step: `第 3 关 ·「${policyLabel}」方案`,
        label: !hasShellTool
          ? '未开启「运行命令」开关'
          : !whitelistOk
            ? '开关已开，但允许命令白名单为空'
            : `已放行 ${cmdList.length} 个白名单命令`,
        passed: policyOk,
        note: policyOk
          ? `如 ${cmdList.slice(0, 4).join(' / ')}${cmdList.length > 4 ? ' 等' : ''}`
          : '需同时开启开关并勾选允许的命令',
      },
    ];
    if (!globalOk) {
      return {
        allowed: false,
        headline: '会被拦下：左下角总开关「允许 AI 修改」关闭时，禁止执行任何终端命令',
        gates,
        fixAction: 'enable_global',
        fixLabel: '立即开启「允许 AI 修改」',
      };
    }
    if (!folderOk) {
      return {
        allowed: false,
        headline: '会被拦下：尚未添加项目文件夹，AI 没有可运行命令的工作目录',
        gates,
        fixAction: 'go_folders',
        fixLabel: '去添加项目文件夹',
      };
    }
    if (!hasShellTool) {
      return {
        allowed: false,
        headline: `会被拦下：当前方案「${policyLabel}」尚未开启运行命令开关`,
        gates,
        fixAction: 'enable_exec_with_cmds',
        fixLabel:
          cmdList.length > 0
            ? `一键开启运行命令（沿用已选的 ${cmdList.length} 个命令）`
            : '一键开启并勾选常用开发命令',
      };
    }
    if (!whitelistOk) {
      return {
        allowed: false,
        headline: `会被拦下：虽然开启了运行命令，但「允许运行的命令」列表为空`,
        gates,
        fixAction: 'add_common_cmds',
        fixLabel: '一键勾选 git / npm / python 等常用命令',
      };
    }
    return {
      allowed: true,
      headline: `可以通过：AI 可在项目目录内运行白名单中的 ${cmdList.length} 类命令（未列入的命令仍自动拦截）`,
      gates,
    };
  }

  // control_desktop
  const globalOk = globalMode === 'readwrite';
  const maxMode = policy.desktop_policy?.max_mode || 'dry_run';
  const canAct = Boolean(enabled.desktop_ui_act || enabled.desktop_input);
  const modeAllowsClick = maxMode === 'background' || maxMode === 'drive';
  const policyOk = canAct && modeAllowsClick;

  const gates: SimGateResult[] = [
    {
      step: '第 1 关 · 左下角总开关',
      label: globalOk ? '「允许 AI 修改」已开启' : '「允许 AI 修改」已关闭',
      passed: globalOk,
      note: globalOk ? '已放行桌面交互' : '总闸关闭时仅允许看窗口不点击',
    },
    {
      step: '第 2 关 · 隐私窗口保护',
      label: '密码框打码与网银/支付遮罩自动生效',
      passed: true,
      note: '双击 Esc 随时急停',
    },
    {
      step: `第 3 关 ·「${policyLabel}」方案`,
      label: !canAct
        ? '未开启桌面点击/键鼠开关'
        : !modeAllowsClick
          ? '桌面模式设为「仅看画面与预演」'
          : maxMode === 'drive' && enabled.desktop_input
            ? '允许接管真实键鼠'
            : '允许后台静默点击（不抢鼠标）',
      passed: policyOk,
      note: policyOk ? '按策略上限受控执行' : '当前禁止点击屏幕控件',
    },
  ];
  if (!globalOk) {
    return {
      allowed: false,
      headline: '会被拦下：左下角总开关「允许 AI 修改」关闭时，禁止 AI 点击或操作桌面',
      gates,
      fixAction: 'enable_global',
      fixLabel: '立即开启「允许 AI 修改」',
    };
  }
  if (!policyOk) {
    return {
      allowed: false,
      headline: `会被拦下：当前方案「${policyLabel}」未放行桌面点击操作（仅只读或预演）`,
      gates,
      fixAction: 'enable_desktop_bg',
      fixLabel: '开启「后台静默点击」（不抢鼠标）',
    };
  }
  return {
    allowed: true,
    headline:
      maxMode === 'drive' && enabled.desktop_input
        ? `可以通过：AI 可在非隐私窗口执行键鼠操作（移动鼠标即暂停，双击 Esc 急停）`
        : `可以通过：AI 可在后台静默点击非隐私窗口控件（不抢走你的鼠标）`,
    gates,
  };
}
