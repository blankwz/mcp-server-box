import { Button, Input, Popconfirm, Select, Space, Switch, Tooltip } from 'antd';
import {
  CodeOutlined,
  DesktopOutlined,
  DownOutlined,
  EditOutlined,
  EyeOutlined,
  FolderOpenOutlined,
  QuestionCircleOutlined,
  RightOutlined,
  SearchOutlined,
  WarningOutlined,
} from '@ant-design/icons';
import React, { useState } from 'react';
import {
  AllowedAppEntry,
  DesktopExecutionMode,
  DesktopPolicy,
  PoliciesOverview,
  PolicyProfile,
} from '../../api';
import { getToolMeta } from '../../components/ToolNameBadge';
import { hasActiveTextSelection } from '../../utils/magpieUx';
import { DirBrowserModal } from '../workspaces/DirBrowserModal';
import styles from './tools.module.css';

export interface ToolGroupDef {
  id: string;
  focusId: string;
  icon: React.ReactNode;
  title: string;
  danger?: boolean;
  tools: { name: string; riskNote?: string }[];
}

export const TOOL_GROUPS: ToolGroupDef[] = [
  {
    id: 'read',
    focusId: 'policy-group-read',
    icon: <EyeOutlined />,
    title: '查看代码',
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
    icon: <EditOutlined />,
    title: '修改代码',
    danger: true,
    tools: [
      {
        name: 'model_ask',
        riskNote: '经本机 Magpie 网关调度其他模型执行子任务（消耗对应模型配额/费用）',
      },
      { name: 'task_create', riskNote: '在项目 .mcp-server-box/tasks/ 目录下新建任务 Markdown 文件' },
      { name: 'task_update', riskNote: '更新项目任务状态、优先级或追加进展记录' },
      { name: 'worktree_create', riskNote: '在仓库外部创建独立 Git Worktree 目录与分支以隔离并行开发' },
      { name: 'worktree_remove', riskNote: '移除任务隔离 Git Worktree 目录（保护主工作区不被删除）' },
      { name: 'worktree_finish', riskNote: '自动提交隔离分支、合并回主分支并清理临时 Worktree' },
      { name: 'fs_patch', riskNote: '会修改文件内容，修改前自动留档可撤销' },
      { name: 'fs_write', riskNote: '可新建或覆盖文件，修改前自动留档可撤销' },
      { name: 'fs_delete', riskNote: '会删除文件，删除前自动留档可撤销' },
      { name: 'fs_move', riskNote: '会移动或重命名文件/目录' },
      { name: 'fs_apply_edits', riskNote: '一次提交多处文件修改，支持整批撤销' },
    ],
  },
  {
    id: 'sys',
    focusId: 'policy-group-sys',
    icon: <SearchOutlined />,
    title: '排查系统',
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
    icon: <CodeOutlined />,
    title: '运行命令与程序',
    danger: true,
    tools: [
      { name: 'shell_exec', riskNote: '在项目目录内运行允许列表中的命令' },
      { name: 'proc_start', riskNote: '启动常驻后台程序（如开发服务器）' },
      { name: 'proc_logs' },
      { name: 'proc_stop', riskNote: '停止正在运行的后台程序' },
      { name: 'term_open', riskNote: '打开交互式终端会话' },
      { name: 'term_send', riskNote: '向终端发送命令' },
      { name: 'term_close' },
      { name: 'sys_service_control', riskNote: '查询或启停受控白名单内的本机系统服务' },
    ],
  },
  {
    id: 'desktop',
    focusId: 'policy-group-desktop',
    icon: <DesktopOutlined />,
    title: '桌面',
    danger: true,
    tools: [
      { name: 'desktop_windows' },
      { name: 'desktop_ui_tree' },
      { name: 'desktop_screenshot', riskNote: 'AI 将能看到当前屏幕画面（自动遮罩黑名单应用）' },
      { name: 'desktop_clipboard', riskNote: '读取或修改系统剪贴板文本' },
      { name: 'desktop_open', riskNote: '使用本机默认程序打开网址或文件' },
      { name: 'desktop_launch_app', riskNote: '按预配置别名脱离式启动白名单内的本机桌面应用' },
      { name: 'desktop_close_window', riskNote: '优雅关闭指定的桌面窗口（含系统进程保护）' },
      { name: 'desktop_ui_act', riskNote: 'Background 模式通过无障碍接口操作控件，不移动鼠标' },
      { name: 'desktop_input', riskNote: 'Drive 模式接管键鼠执行指令流（双击 Esc 急停）' },
    ],
  },
];

const QUICK_COMMANDS = ['npm', 'cargo', 'git status', 'pnpm', 'python'];
export const TOTAL_TOOLS = TOOL_GROUPS.reduce((sum, g) => sum + g.tools.length, 0);

export interface PolicyToolGroupsSectionProps {
  overview: PoliciesOverview;
  activePolicy: PolicyProfile;
  expandedGroups: Record<string, boolean>;
  onToggleExpand: (groupId: string) => void;
  onUpdatePolicy: (updater: (p: PolicyProfile) => PolicyProfile) => void;
  onUpdateOverview: (next: PoliciesOverview) => void;
}

export function PolicyToolGroupsSection({
  overview,
  activePolicy,
  expandedGroups,
  onToggleExpand,
  onUpdatePolicy,
  onUpdateOverview,
}: PolicyToolGroupsSectionProps) {
  const [newAppAlias, setNewAppAlias] = useState('');
  const [newAppPath, setNewAppPath] = useState('');
  const [browseAppOpen, setBrowseAppOpen] = useState(false);

  const addQuickCommand = (cmd: string) => {
    if (activePolicy.shell_whitelist.includes(cmd)) return;
    onUpdatePolicy((p) => ({
      ...p,
      shell_whitelist: [...p.shell_whitelist, cmd],
    }));
  };

  const addAllowedApp = () => {
    const alias = newAppAlias.trim();
    const path = newAppPath.trim();
    if (!alias || !path) return;
    const existing = activePolicy.allowed_apps || [];
    if (existing.some((a) => a.alias.toLowerCase() === alias.toLowerCase())) return;
    const next: AllowedAppEntry = { alias, path, args: [], description: '' };
    onUpdatePolicy((p) => ({
      ...p,
      allowed_apps: [...(p.allowed_apps || []), next],
    }));
    setNewAppAlias('');
    setNewAppPath('');
  };

  const removeAllowedApp = (alias: string) => {
    onUpdatePolicy((p) => ({
      ...p,
      allowed_apps: (p.allowed_apps || []).filter((a) => a.alias !== alias),
    }));
  };

  return (
    <div className="mb-stack-12">
      {TOOL_GROUPS.map((group) => {
        const enabledInGroup = group.tools.filter((t) => !!activePolicy.enabled_tools[t.name]).length;
        const allOn = enabledInGroup === group.tools.length;
        const isOpen = !!expandedGroups[group.id];

        const dp: DesktopPolicy = activePolicy.desktop_policy || {
          max_mode: 'dry_run',
          allowed_apps: [],
          excluded_apps: [],
          redact_passwords: true,
          allow_raw_coordinates: false,
          blocked_hotkeys: [],
          sensitive_action_keywords: [],
        };
        const patchDp = (patch: Partial<DesktopPolicy>) =>
          onUpdatePolicy((p) => ({
            ...p,
            desktop_policy: { ...dp, ...patch },
          }));

        return (
          <div key={group.id} className={styles.groupCard} data-focus-id={group.focusId}>
            <div
              className={styles.groupHeader}
              role="button"
              tabIndex={0}
              aria-expanded={isOpen}
              onClick={() => {
                if (hasActiveTextSelection()) return;
                onToggleExpand(group.id);
              }}
              onKeyDown={(e) => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault();
                  onToggleExpand(group.id);
                }
              }}
            >
              <div className="mb-row">
                {isOpen ? (
                  <DownOutlined className="mb-text-xs mb-tertiary" />
                ) : (
                  <RightOutlined className="mb-text-xs mb-tertiary" />
                )}
                <span className="mb-muted">{group.icon}</span>
                <span className="mb-text-md mb-fw-600">{group.title}</span>
                {group.danger && <WarningOutlined className="mb-warning mb-text-xs" />}
                <span className="mb-text-xs mb-muted mb-tabular">
                  已开 {enabledInGroup}/{group.tools.length}
                </span>
              </div>

              <div onClick={(e) => e.stopPropagation()}>
                <Switch
                  size="small"
                  checked={allOn}
                  onChange={(checked) => {
                    onUpdatePolicy((p) => {
                      const nextTools = { ...p.enabled_tools };
                      for (const t of group.tools) {
                        nextTools[t.name] = checked;
                      }
                      return { ...p, enabled_tools: nextTools };
                    });
                  }}
                />
              </div>
            </div>

            {isOpen && (
              <div className={styles.groupBody}>
                <div>
                  {group.tools.map((t) => {
                    const meta = getToolMeta(t.name);
                    return (
                      <div className={styles.toolRow} key={t.name}>
                        <div className={styles.toolRowMain}>
                          <div className="mb-row-wrap">
                            <span className="mb-text-sm mb-fw-500">{meta.label}</span>
                            {t.riskNote && (
                              <Tooltip title={t.riskNote}>
                                <WarningOutlined className="mb-warning mb-text-xs" />
                              </Tooltip>
                            )}
                            <span className="mb-mono mb-text-xs mb-tertiary">{t.name}</span>
                          </div>
                          <div className="mb-text-xs mb-muted">{t.riskNote || meta.desc}</div>
                        </div>
                        <Switch
                          size="small"
                          checked={!!activePolicy.enabled_tools[t.name]}
                          onChange={(checked) =>
                            onUpdatePolicy((p) => ({
                              ...p,
                              enabled_tools: { ...p.enabled_tools, [t.name]: checked },
                            }))
                          }
                        />
                      </div>
                    );
                  })}
                </div>

                {group.id === 'exec' && (
                  <div className={styles.subConfig}>
                    <div>
                      <div className={styles.fieldLabel}>允许运行的命令</div>
                      <div className="mb-row-wrap">
                        <span className="mb-text-xs mb-muted">常用快捷添加：</span>
                        {QUICK_COMMANDS.map((cmd) => (
                          <Button key={cmd} size="small" onClick={() => addQuickCommand(cmd)}>
                            + {cmd}
                          </Button>
                        ))}
                      </div>
                      <Select
                        mode="tags"
                        open={false}
                        suffixIcon={null}
                        className="mb-w-full"
                        value={activePolicy.shell_whitelist}
                        placeholder="输入命令后回车添加，留空表示不允许运行任何命令"
                        onChange={(vals) =>
                          onUpdatePolicy((p) => ({ ...p, shell_whitelist: vals }))
                        }
                      />
                    </div>

                    <div>
                      <div className={styles.fieldLabel}>允许启动的后台程序</div>
                      <Select
                        mode="tags"
                        open={false}
                        suffixIcon={null}
                        className="mb-w-full"
                        value={activePolicy.proc_whitelist}
                        placeholder="输入程序命令后回车添加，例如 npm run dev"
                        onChange={(vals) =>
                          onUpdatePolicy((p) => ({ ...p, proc_whitelist: vals }))
                        }
                      />
                    </div>

                    <div>
                      <div className={`${styles.fieldLabel} ${styles.labelWithTip}`}>
                        <span>受控本机服务白名单（sys_service_control）</span>
                        <Tooltip title="控制允许 AI 通过 sys_service_control 执行启动（start）、停止（stop）或重启（restart）的本机系统服务名（如 Windows 服务 GameViewerService 或 Linux systemd 服务）。未加白的服务仅允许只读查询状态，防止误停关键系统服务。">
                          <QuestionCircleOutlined className={styles.tipIcon} />
                        </Tooltip>
                      </div>
                      <Select
                        mode="tags"
                        open={false}
                        suffixIcon={null}
                        className={styles.fullWidth}
                        value={activePolicy.allowed_services || []}
                        placeholder="输入允许启停的服务名后回车添加，例如 GameViewerService"
                        onChange={(vals) =>
                          onUpdatePolicy((p) => ({ ...p, allowed_services: vals }))
                        }
                      />
                    </div>

                    <div>
                      <div className={`${styles.fieldLabel} ${styles.labelWithTip}`}>
                        <span>受控本机应用白名单（desktop_launch_app）</span>
                        <Tooltip title="预先登记允许 AI 远程启动的本机桌面软件（配置简短别名与可执行文件路径）。AI 只能按别名脱离式拉起已登记程序，无法传入任意路径，既方便远程重启客户端（如网易 UU），又守住安全边界。">
                          <QuestionCircleOutlined className={styles.tipIcon} />
                        </Tooltip>
                      </div>
                      <div className={styles.appAddRow}>
                        <Input
                          size="small"
                          className={styles.appAliasInput}
                          value={newAppAlias}
                          placeholder="别名，如 uu"
                          onChange={(e) => setNewAppAlias(e.target.value)}
                        />
                        <Space.Compact size="small" className={styles.appPathCompact}>
                          <Input
                            value={newAppPath}
                            placeholder="点击右侧「浏览」选择可执行文件，或粘贴绝对路径"
                            onChange={(e) => setNewAppPath(e.target.value)}
                          />
                          <Button
                            icon={<FolderOpenOutlined />}
                            onClick={() => setBrowseAppOpen(true)}
                          >
                            浏览
                          </Button>
                        </Space.Compact>
                        <Button
                          size="small"
                          type="primary"
                          disabled={!newAppAlias.trim() || !newAppPath.trim()}
                          onClick={addAllowedApp}
                        >
                          添加应用
                        </Button>
                      </div>
                      {(activePolicy.allowed_apps || []).length > 0 && (
                        <div className={`mb-stack-8 ${styles.appList}`}>
                          {(activePolicy.allowed_apps || []).map((app) => (
                            <div key={app.alias} className="mb-row-between mb-text-xs">
                              <span>
                                <strong>{app.alias}</strong> — <code>{app.path}</code>
                              </span>
                              <Popconfirm
                                title={`移除受控应用「${app.alias}」？`}
                                okText="移除"
                                cancelText="取消"
                                onConfirm={() => removeAllowedApp(app.alias)}
                              >
                                <Button size="small" danger type="link">
                                  移除
                                </Button>
                              </Popconfirm>
                            </div>
                          ))}
                        </div>
                      )}
                    </div>

                    <div>
                      <div className={styles.fieldLabel}>额外禁止的关键词（全局生效）</div>
                      <Select
                        mode="tags"
                        open={false}
                        suffixIcon={null}
                        className="mb-w-full"
                        value={overview.blocked_command_patterns || []}
                        placeholder="例如 docker rm、npm publish（系统已内置高危删除与提权拦截）"
                        onChange={(vals) =>
                          onUpdateOverview({ ...overview, blocked_command_patterns: vals })
                        }
                      />
                    </div>
                  </div>
                )}

                {group.id === 'desktop' && (
                  <div className={styles.subConfig}>
                    <div className={styles.fieldGrid3}>
                      <div>
                        <div className={styles.fieldLabel}>最高桌面操控模式（策略上限）</div>
                        <Select
                          style={{ width: '100%' }}
                          value={dp.max_mode}
                          options={[
                            { value: 'dry_run', label: 'Dry-run（仅预演标注，不注入输入）' },
                            { value: 'background', label: 'Background（无障碍接口，不抢鼠标）' },
                            { value: 'drive', label: 'Drive（允许接管真实键鼠）' },
                          ]}
                          onChange={(val: DesktopExecutionMode) => patchDp({ max_mode: val })}
                        />
                      </div>
                      <div>
                        <div className={styles.fieldLabel}>密码框强制脱敏</div>
                        <Switch
                          checked={dp.redact_passwords}
                          onChange={(v) => patchDp({ redact_passwords: v })}
                        />
                      </div>
                      <div>
                        <div className={styles.fieldLabel}>允许裸像素坐标点击</div>
                        <Switch
                          checked={dp.allow_raw_coordinates}
                          onChange={(v) => patchDp({ allow_raw_coordinates: v })}
                        />
                      </div>
                    </div>

                    <div className={styles.fieldGrid2}>
                      <div>
                        <div className={styles.fieldLabel}>允许操作的应用白名单（留空不限）</div>
                        <Select
                          mode="tags"
                          open={false}
                          suffixIcon={null}
                          className="mb-w-full"
                          value={dp.allowed_apps}
                          placeholder="例如 Code.exe、chrome.exe"
                          onChange={(vals) => patchDp({ allowed_apps: vals })}
                        />
                      </div>
                      <div>
                        <div className={styles.fieldLabel}>隐私黑名单（截屏遮罩 & 禁止读取）</div>
                        <Select
                          mode="tags"
                          open={false}
                          suffixIcon={null}
                          className="mb-w-full"
                          value={dp.excluded_apps}
                          placeholder="例如 1password、keepass"
                          onChange={(vals) => patchDp({ excluded_apps: vals })}
                        />
                      </div>
                    </div>

                    <div className={styles.fieldGrid2}>
                      <div>
                        <div className={styles.fieldLabel}>拦截的高危快捷键</div>
                        <Select
                          mode="tags"
                          open={false}
                          suffixIcon={null}
                          className="mb-w-full"
                          value={dp.blocked_hotkeys}
                          placeholder="例如 alt+f4、win+l、ctrl+alt+del"
                          onChange={(vals) => patchDp({ blocked_hotkeys: vals })}
                        />
                      </div>
                      <div>
                        <div className={styles.fieldLabel}>敏感按钮/操作关键词拦截</div>
                        <Select
                          mode="tags"
                          open={false}
                          suffixIcon={null}
                          className="mb-w-full"
                          value={dp.sensitive_action_keywords}
                          placeholder="例如 删除、支付、转账、delete、pay"
                          onChange={(vals) => patchDp({ sensitive_action_keywords: vals })}
                        />
                      </div>
                    </div>
                  </div>
                )}
              </div>
            )}
          </div>
        );
      })}
      <DirBrowserModal
        open={browseAppOpen}
        mode="file"
        initialPath={newAppPath.trim() || undefined}
        onCancel={() => setBrowseAppOpen(false)}
        onConfirm={(selectedFile) => {
          setNewAppPath(selectedFile);
          if (!newAppAlias.trim()) {
            const base = selectedFile.split(/[\\/]/).pop() || '';
            const stem = base.replace(/\.[^.]+$/, '');
            if (stem) setNewAppAlias(stem);
          }
          setBrowseAppOpen(false);
        }}
      />
    </div>
  );
}
