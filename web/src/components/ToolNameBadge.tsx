import React from 'react';
import { Space, Tag, Tooltip, Typography } from 'antd';

export interface ToolMeta {
  label: string;
  desc: string;
  risk: 'readonly' | 'write' | 'exec' | 'desktop' | 'system';
}

export const TOOL_META: Record<string, ToolMeta> = {
  // 工作空间发现与只读
  workspace_list: {
    label: '工作空间清单',
    desc: '列出当前 Token 有权访问的工作空间标识、别名、项目说明与读写权限',
    risk: 'readonly',
  },
  skill_list: {
    label: '技能清单',
    desc: '列出本机已启用的 SKILL.md 技能名称、触发描述与附带资源文件',
    risk: 'readonly',
  },
  skill_read: {
    label: '读取技能',
    desc: '读取指定本机技能的完整 SKILL.md 指令或目录内附带参考文档/脚本',
    risk: 'readonly',
  },
  task_list: {
    label: '项目任务清单',
    desc: '列出项目 .mcp-server-box/tasks/*.md 待办任务的状态、优先级与分支',
    risk: 'readonly',
  },
  task_get: {
    label: '读取任务详情',
    desc: '读取指定项目任务的完整 Markdown 需求说明、验收标准与进展记录',
    risk: 'readonly',
  },
  worktree_list: {
    label: 'Worktree 清单',
    desc: '列出 Git 仓库的主工作树与所有隔离任务 Worktree 分支及路径',
    risk: 'readonly',
  },
  fs_tree: {
    label: '目录树浏览',
    desc: '查看工作空间内的文件夹与文件结构（自动遵循 .gitignore 与 .mcpignore）',
    risk: 'readonly',
  },
  fs_read: {
    label: '读取文件',
    desc: '按行号范围或 tail_lines 末尾行读取工作空间内的文本文件内容',
    risk: 'readonly',
  },
  fs_read_batch: {
    label: '批量读文件',
    desc: '单次请求同时读取最多 10 个文件，大幅降低远程 AI 的往返延迟',
    risk: 'readonly',
  },
  fs_read_image: {
    label: '读取图片',
    desc: '读取工作空间内 PNG/JPEG/WebP 图片（≤5MB）并直接返回给 AI 查看',
    risk: 'readonly',
  },
  fs_search: {
    label: '全文正则搜索',
    desc: '使用 ripgrep 引擎在工作空间内进行高速正则表达式全文检索',
    risk: 'readonly',
  },
  fs_batch_search: {
    label: '批量并发搜索',
    desc: '单次并发执行最多 20 条 literal/regex/glob 查询并自动落盘超长结果，大幅减少远程往返',
    risk: 'readonly',
  },
  fs_quick_outline: {
    label: '多文件代码大纲',
    desc: '单次扫描最多 40 个文件，提取函数/结构体/类/接口/Markdown 标题精确行号',
    risk: 'readonly',
  },
  model_list: {
    label: '查询可用模型',
    desc: '列出本机 Magpie 网关暴露的模型与路由组（含上下文窗口与单价）',
    risk: 'readonly',
  },
  session_list: {
    label: '查询 MCP 会话',
    desc: '列出通过本 MCP 管理的会话与聚合 Token/缓存命中率统计',
    risk: 'readonly',
  },

  // 工作空间写入
  model_ask: {
    label: '调度其他模型',
    desc: '经本机 Magpie 网关向其他模型派发子任务（支持 continuation_id 续接与本地文件附带），会产生模型调用配额/费用',
    risk: 'write',
  },
  task_create: {
    label: '新建项目任务',
    desc: '在项目 .mcp-server-box/tasks/ 目录下自动编号创建 T-NNN.md 任务文件',
    risk: 'write',
  },
  task_update: {
    label: '更新任务状态',
    desc: '更新项目任务状态（in_progress/in_review/blocked/done）并带时间戳追加进展记录',
    risk: 'write',
  },
  worktree_create: {
    label: '创建任务 Worktree',
    desc: '在仓库外创建独立 Git Worktree 与分支，返回 <workspace>@<task_id> 隔离工作区标识',
    risk: 'write',
  },
  worktree_remove: {
    label: '清理任务 Worktree',
    desc: '移除指定任务的隔离 Git Worktree 目录并清理任务文件引用（保护主仓库）',
    risk: 'write',
  },
  worktree_finish: {
    label: '合并并清理 Worktree',
    desc: '自动提交隔离分支改动、主区干净时安全合并回主分支（冲突自动回滚保护）并清理临时 Worktree 与分支',
    risk: 'write',
  },
  fs_patch: {
    label: '增量补丁修改',
    desc: '精确替换文件片段并返回 Diff；写入前自动快照，支持次数校验与模糊纠错',
    risk: 'write',
  },
  fs_write: {
    label: '写入/新建文件',
    desc: '新建或覆写文件；写入前自动快照，且对未读过的已有文件启用先读后改防护',
    risk: 'write',
  },
  fs_delete: {
    label: '删除文件',
    desc: '删除工作空间内指定文件；删除前自动留档原始内容到 SQLite 支持一键回滚',
    risk: 'write',
  },
  fs_move: {
    label: '移动/重命名',
    desc: '在允许的工作空间内移动或重命名文件/目录；操作前自动写入快照表',
    risk: 'write',
  },
  fs_apply_edits: {
    label: '原子批量编辑',
    desc: '在单文件写锁保护下批量提交多处 EOL 归一化修改，共享同一回滚批次，支持 dry_run 与验证命令',
    risk: 'write',
  },

  // 环境与系统排查
  env_runtime: {
    label: '运行时检测',
    desc: '检测宿主机已安装的 Python、Node、npm、Go、Rust、Cargo、Docker、Git 版本',
    risk: 'readonly',
  },
  env_vars: {
    label: '脱敏环境变量',
    desc: '读取宿主机环境变量（自动对含 KEY/SECRET/TOKEN/PASS/PWD 的项强制脱敏）',
    risk: 'readonly',
  },
  env_ports: {
    label: '监听端口查询',
    desc: '列出宿主机当前正在监听的本地 TCP/UDP 端口列表',
    risk: 'readonly',
  },
  sys_overview: {
    label: '系统资源概况',
    desc: '获取宿主机 CPU、内存、Swap、运行时长与磁盘使用率总览',
    risk: 'readonly',
  },
  sys_processes: {
    label: '进程列表排查',
    desc: '按 CPU/内存/PID 排序并按名称过滤当前宿主机运行中的进程',
    risk: 'readonly',
  },
  sys_log_tail: {
    label: '日志尾部检索',
    desc: '读取工作空间内日志文件末尾 N 行，支持按关键词过滤排查异常',
    risk: 'readonly',
  },
  local_http_probe: {
    label: '本机接口探测',
    desc: '仅限向 127.0.0.1 / localhost 发送 HTTP 请求，用于自测本地服务健康状态',
    risk: 'readonly',
  },
  net_probe: {
    label: '网络连通探测',
    desc: '纯原生只读 DNS 解析与多端口 TCP 并发探测（返回 open/refused/timeout 与延时，无需 Shell）',
    risk: 'readonly',
  },

  // 持久交互式终端
  term_open: {
    label: '打开持久终端',
    desc: '在指定工作空间启动持久 Shell/REPL 会话（跨多轮保留 cwd、环境变量与 venv）',
    risk: 'exec',
  },
  term_send: {
    label: '终端发送命令',
    desc: '向持久终端发送命令或交互输入并智能等待增量输出，受高危黑名单与白名单双重保护',
    risk: 'exec',
  },
  term_close: {
    label: '关闭持久终端',
    desc: '关闭指定持久终端会话并采用进程树级强杀彻底回收子进程',
    risk: 'exec',
  },

  // 桌面轻量控制
  desktop_windows: {
    label: '可见窗口列表',
    desc: '只读列出当前桌面所有可见窗口的 PID、进程名与窗口标题',
    risk: 'desktop',
  },
  desktop_screenshot: {
    label: '主屏截图',
    desc: '截取当前主屏幕画面并压缩为 JPEG/PNG 返回，让 AI 实时看到电脑画面',
    risk: 'desktop',
  },
  desktop_clipboard: {
    label: '系统剪贴板',
    desc: '读取或写入系统剪贴板纯文本（全局只读模式下自动拦截写操作）',
    risk: 'desktop',
  },
  desktop_open: {
    label: '系统默认打开',
    desc: '调用系统默认程序打开 HTTP/HTTPS 网址或已授权工作空间内的文件/文件夹',
    risk: 'desktop',
  },
  desktop_close_window: {
    label: '优雅关闭窗口',
    desc: '向目标窗口发送 WM_CLOSE 优雅关闭，受系统/终端进程黑名单保护',
    risk: 'desktop',
  },
  desktop_ui_tree: {
    label: '读取窗口控件树',
    desc: '通过 Windows UIA 读取目标窗口可交互控件编号 (#1, #2...)，密码框强制脱敏',
    risk: 'readonly',
  },
  desktop_ui_act: {
    label: '后台操控控件 (UIA)',
    desc: 'Background 模式直接通过无障碍接口点击/输入控件，不抢占用户鼠标',
    risk: 'desktop',
  },
  desktop_input: {
    label: '键鼠指令流 (Drive)',
    desc: '按序执行点击/输入/快捷键/滚动（默认 dry_run；支持双击 Esc 急停与人工接管暂停）',
    risk: 'exec',
  },

  // 受控命令与后台进程池
  shell_exec: {
    label: '受控短命令',
    desc: '在工作空间内执行单次白名单命令，受高危黑名单、超时强杀与熔断开关保护',
    risk: 'exec',
  },
  proc_start: {
    label: '启动后台服务',
    desc: '在工作空间内托管启动长时运行服务（仅限白名单命令，支持日志查看与强杀）',
    risk: 'exec',
  },
  proc_logs: {
    label: '后台进程日志',
    desc: '读取托管后台进程最近的 stdout/stderr 输出与运行状态',
    risk: 'readonly',
  },
  proc_stop: {
    label: '停止后台进程',
    desc: '按 proc_id 强制终止托管后台进程及其整个子进程树',
    risk: 'exec',
  },

  // 系统与鉴权事件
  mcp_http_auth: {
    label: 'MCP 鉴权校验',
    desc: 'HTTP /mcp 入口的 Bearer / OAuth 2.1 令牌、IP 白名单与熔断状态校验事件',
    risk: 'system',
  },
  admin_purge_logs: {
    label: '管理员清理日志',
    desc: '管理员通过密码验证执行审计日志/快照清理后留下的防篡改审计记录',
    risk: 'system',
  },
  doctor_probe: {
    label: 'Doctor 健康自检',
    desc: '运行 mcp-server-box doctor CLI 体检时执行的 SQLite 可写性探测记录',
    risk: 'system',
  },
};

const RISK_COLOR: Record<ToolMeta['risk'], string> = {
  readonly: 'geekblue',
  write: 'orange',
  exec: 'red',
  desktop: 'purple',
  system: 'default',
};

const RISK_LABEL: Record<ToolMeta['risk'], string> = {
  readonly: '只读',
  write: '写入·自动快照',
  exec: '高危·命令/终端',
  desktop: '桌面控制',
  system: '系统事件',
};

export function getToolMeta(name: string): ToolMeta {
  if (TOOL_META[name]) {
    return TOOL_META[name];
  }
  const sepIdx = name.indexOf('__');
  if (sepIdx > 0 && sepIdx < name.length - 2) {
    const prefix = name.slice(0, sepIdx);
    const remote = name.slice(sepIdx + 2);
    return {
      label: `上游 ${prefix} · ${remote}`,
      desc: `通过上游 MCP 代理「${prefix}」转发调用远端工具 ${remote}`,
      risk: 'desktop',
    };
  }
  return {
    label: name,
    desc: `MCP 工具：${name}`,
    risk: 'system',
  };
}

interface BadgeProps {
  name: string;
  compact?: boolean;
}

export const ToolNameBadge: React.FC<BadgeProps> = ({ name, compact = false }) => {
  const meta = getToolMeta(name);
  const color = RISK_COLOR[meta.risk];

  return (
    <Tooltip
      title={
        <div style={{ maxWidth: 280 }}>
          <div className="fw-600" style={{ marginBottom: 4 }}>
            {meta.label} <span className="font-mono" style={{ opacity: 0.75, fontWeight: 400 }}>({name})</span>
          </div>
          <div className="text-12">{meta.desc}</div>
          <div className="text-12" style={{ marginTop: 6, opacity: 0.85 }}>
            分类：{RISK_LABEL[meta.risk]}
          </div>
        </div>
      }
    >
      <Space size={6} style={{ cursor: 'help' }}>
        <Tag color={color} style={{ margin: 0 }}>
          {meta.label}
        </Tag>
        {!compact && (
          <Typography.Text type="secondary" className="font-mono text-12">
            {name}
          </Typography.Text>
        )}
      </Space>
    </Tooltip>
  );
};
