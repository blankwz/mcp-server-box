import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Button,
  Card,
  Col,
  Collapse,
  InputNumber,
  Modal,
  Row,
  Select,
  Skeleton,
  Space,
  Switch,
  Tag,
  Tooltip,
  message,
} from 'antd';
import {
  DownOutlined,
  RightOutlined,
  SaveOutlined,
  WarningOutlined,
} from '@ant-design/icons';
import {
  DesktopExecutionMode,
  DesktopPolicy,
  PoliciesOverview,
  PolicyProfile,
  TokenItem,
  apiFetch,
} from '../api';
import { getToolMeta } from '../components/ToolNameBadge';
import { PageHeader } from '../components/ui';
import { useNavigation } from '../utils/navigation';
import {
  POLICY_FRIENDLY_DESC,
  getPolicyBadgeColor,
  getPolicyDisplayName,
} from '../utils/terminology';
import { UpstreamMcpSection } from './tools/UpstreamMcpSection';
import { SkillsSection } from './tools/SkillsSection';
import { SecurityGuardsSection } from '../components/SecurityGuardsSection';
import { ToolGroupsAndPinsSection } from '../components/ToolGroupsAndPinsSection';

interface ToolGroupDef {
  id: string;
  focusId: string;
  icon: string;
  title: string;
  danger?: boolean;
  tools: { name: string; riskNote?: string }[];
}

const TOOL_GROUPS: ToolGroupDef[] = [
  {
    id: 'read',
    focusId: 'policy-group-read',
    icon: '📖',
    title: '查看代码',
    tools: [
      { name: 'workspace_list' },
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
    icon: '✏️',
    title: '修改代码',
    danger: true,
    tools: [
      { name: 'model_ask', riskNote: '经本机 Magpie 网关调度其他模型执行子任务（消耗对应模型配额/费用，受白名单与会话熔断限制）' },
      { name: 'task_create', riskNote: '在项目 .mcp-server-box/tasks/ 目录下新建任务 Markdown 文件' },
      { name: 'task_update', riskNote: '更新项目任务状态、优先级或追加进展记录' },
      { name: 'worktree_create', riskNote: '在仓库外部创建独立 Git Worktree 目录与分支以隔离并行开发' },
      { name: 'worktree_remove', riskNote: '移除任务隔离 Git Worktree 目录（保护主工作区不被删除）' },
      { name: 'worktree_finish', riskNote: '完工收尾：自动提交隔离分支、安全合并回主分支（冲突自动回滚保护）并清理临时 Worktree 与分支' },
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
    icon: '🔍',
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
    icon: '▶',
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
    ],
  },
  {
    id: 'desktop',
    focusId: 'policy-group-desktop',
    icon: '🖥',
    title: '桌面',
    danger: true,
    tools: [
      { name: 'desktop_windows' },
      { name: 'desktop_ui_tree' },
      { name: 'desktop_screenshot', riskNote: 'AI 将能看到你当前屏幕的画面（自动对黑名单应用涂黑遮罩）' },
      { name: 'desktop_clipboard', riskNote: '读取或修改系统剪贴板文本' },
      { name: 'desktop_open', riskNote: '使用本机默认程序打开网址或文件' },
      { name: 'desktop_close_window', riskNote: '优雅关闭指定的桌面窗口（含系统进程黑名单保护）' },
      { name: 'desktop_ui_act', riskNote: 'Background 模式通过无障碍接口操作控件，不移动鼠标（受敏感词与密码框保护）' },
      { name: 'desktop_input', riskNote: 'Drive 模式接管键鼠执行指令流（支持双击 Esc 急停与人工移动鼠标自动暂停）' },
    ],
  },
];

const QUICK_COMMANDS = ['npm', 'cargo', 'git status', 'pnpm', 'python'];
const TOTAL_TOOLS = TOOL_GROUPS.reduce((sum, g) => sum + g.tools.length, 0);

export const ToolsPage: React.FC = () => {
  const { params, navigate } = useNavigation();

  const [overview, setOverview] = useState<PoliciesOverview | null>(null);
  const [originalSnapshot, setOriginalSnapshot] = useState<string>('');
  const [tokens, setTokens] = useState<TokenItem[]>([]);
  const [activeId, setActiveId] = useState<string>('low');
  const [expandedGroups, setExpandedGroups] = useState<Record<string, boolean>>({});
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [polData, tokData] = await Promise.all([
        apiFetch<PoliciesOverview>('/api/admin/policies'),
        apiFetch<TokenItem[]>('/api/admin/tokens'),
      ]);
      setOverview(polData);
      setOriginalSnapshot(JSON.stringify(polData));
      setTokens(tokData);
      if (polData.policies.length > 0 && !polData.policies.some((p) => p.id === activeId)) {
        setActiveId(polData.policies[0].id);
      }
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  useEffect(() => {
    if (params.policy) {
      setActiveId(params.policy);
    }
    if (params.focus) {
      const match = TOOL_GROUPS.find((g) => g.focusId === params.focus);
      if (match) {
        setExpandedGroups((prev) => ({ ...prev, [match.id]: true }));
      }
    }
  }, [params.policy, params.focus]);

  const isDirty = useMemo(() => {
    if (!overview || !originalSnapshot) return false;
    return JSON.stringify(overview) !== originalSnapshot;
  }, [overview, originalSnapshot]);

  const activePolicy = overview?.policies.find((p) => p.id === activeId) || overview?.policies[0];

  const handleSelectPolicy = (nextId: string) => {
    if (nextId === activeId) return;
    if (isDirty) {
      Modal.confirm({
        title: '有尚未保存的更改',
        content: '切换权限方案前，是否先放弃当前未保存的更改？',
        okText: '放弃并切换',
        cancelText: '留下继续编辑',
        onOk: () => {
          if (originalSnapshot) {
            setOverview(JSON.parse(originalSnapshot));
          }
          setActiveId(nextId);
        },
      });
      return;
    }
    setActiveId(nextId);
  };

  const updateActivePolicy = (updater: (p: PolicyProfile) => PolicyProfile) => {
    if (!overview || !activePolicy) return;
    setOverview({
      ...overview,
      policies: overview.policies.map((p) => (p.id === activePolicy.id ? updater(p) : p)),
    });
  };

  const handleSave = async () => {
    if (!overview || !activePolicy) return;
    setSaving(true);
    try {
      await apiFetch(`/api/admin/policies/${encodeURIComponent(activePolicy.id)}`, {
        method: 'PUT',
        body: JSON.stringify({
          name: activePolicy.name,
          description: activePolicy.description,
          enabled_tools: activePolicy.enabled_tools,
          shell_whitelist: activePolicy.shell_whitelist,
          proc_whitelist: activePolicy.proc_whitelist,
          desktop_policy: activePolicy.desktop_policy,
          default_upstream_mode: activePolicy.default_upstream_mode,
          upstream_rules: activePolicy.upstream_rules,
        }),
      });
      await apiFetch('/api/admin/limits', {
        method: 'PUT',
        body: JSON.stringify({
          max_output_bytes: overview.max_output_bytes,
          shell_timeout_secs: overview.shell_timeout_secs,
          blocked_command_patterns: overview.blocked_command_patterns || [],
        }),
      });
      setOriginalSnapshot(JSON.stringify(overview));
      message.success(`权限方案「${getPolicyDisplayName(activePolicy.id, activePolicy.name)}」已保存`);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setSaving(false);
    }
  };

  const handleDiscard = () => {
    if (originalSnapshot) {
      setOverview(JSON.parse(originalSnapshot));
    }
  };

  const addQuickCommand = (cmd: string) => {
    if (!activePolicy) return;
    if (activePolicy.shell_whitelist.includes(cmd)) return;
    updateActivePolicy((p) => ({
      ...p,
      shell_whitelist: [...p.shell_whitelist, cmd],
    }));
  };

  if (loading && !overview) {
    return (
      <Space direction="vertical" size={16} style={{ width: '100%' }}>
        <PageHeader
          title="权限方案"
          description="预设三档权限方案，点击卡片调整每档包含的能力。"
        />
        <Card>
          <Skeleton active paragraph={{ rows: 6 }} />
        </Card>
      </Space>
    );
  }

  if (!overview || !activePolicy) return null;

  return (
    <Space direction="vertical" size={20} style={{ width: '100%' }}>
      <PageHeader
        title="权限方案"
        description="规定 AI 可以使用哪些能力。实际生效时，修改与命令还受左侧「允许 AI 修改」总开关和文件夹权限约束。"
      />

      <Row gutter={[16, 16]}>
        {overview.policies.map((p) => {
          const friendly = getPolicyDisplayName(p.id, p.name);
          const desc = POLICY_FRIENDLY_DESC[p.id] || p.description;
          const usedBy = tokens.filter((t) => !t.revoked && t.policy_id === p.id).length;
          const enabledCount = Object.values(p.enabled_tools).filter(Boolean).length;
          const isSelected = p.id === activePolicy.id;
          return (
            <Col xs={24} md={8} key={p.id}>
              <Card
                className="clickable-card"
                onClick={() => handleSelectPolicy(p.id)}
                style={{
                  height: '100%',
                  borderColor: isSelected ? 'var(--color-primary)' : undefined,
                  background: isSelected ? 'var(--color-primary-bg)' : undefined,
                }}
              >
                <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                    <span className="text-16 fw-600 text-primary">{friendly}</span>
                    <Tag color={getPolicyBadgeColor(p.level)} style={{ margin: 0 }}>
                      已开 {enabledCount}/{TOTAL_TOOLS}
                    </Tag>
                  </div>
                  <div className="text-12 text-secondary">{desc}</div>
                  <div style={{ marginTop: 4 }}>
                    <Button
                      type="link"
                      size="small"
                      style={{ padding: 0, height: 'auto' }}
                      onClick={(e) => {
                        e.stopPropagation();
                        navigate('connections', { policy: p.id });
                      }}
                    >
                      已有 {usedBy} 个连接在用 →
                    </Button>
                  </div>
                </div>
              </Card>
            </Col>
          );
        })}
      </Row>

      <Space direction="vertical" size={12} style={{ width: '100%' }}>
        {TOOL_GROUPS.map((group) => {
          const enabledInGroup = group.tools.filter((t) => !!activePolicy.enabled_tools[t.name]).length;
          const allOn = enabledInGroup === group.tools.length;
          const isOpen = !!expandedGroups[group.id];

          return (
            <div key={group.id} className="policy-group-card" data-focus-id={group.focusId}>
              <div
                className="policy-group-header"
                onClick={() =>
                  setExpandedGroups((prev) => ({ ...prev, [group.id]: !prev[group.id] }))
                }
              >
                <Space size={10}>
                  {isOpen ? (
                    <DownOutlined className="text-12 text-tertiary" />
                  ) : (
                    <RightOutlined className="text-12 text-tertiary" />
                  )}
                  <span>{group.icon}</span>
                  <span className="text-14 fw-600 text-primary">{group.title}</span>
                  {group.danger && <WarningOutlined className="text-warning text-13" />}
                  <span className="text-12 text-secondary">
                    已开 {enabledInGroup}/{group.tools.length}
                  </span>
                </Space>

                <div onClick={(e) => e.stopPropagation()}>
                  <Switch
                    size="small"
                    checked={allOn}
                    onChange={(checked) => {
                      updateActivePolicy((p) => {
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
                <div className="policy-group-body">
                  {group.tools.map((t) => {
                    const meta = getToolMeta(t.name);
                    return (
                      <div className="tool-row" key={t.name}>
                        <div style={{ minWidth: 0 }}>
                          <Space size={6}>
                            <span className="text-13 fw-500 text-primary">{meta.label}</span>
                            {t.riskNote && (
                              <Tooltip title={t.riskNote}>
                                <WarningOutlined className="text-warning text-12" />
                              </Tooltip>
                            )}
                            <span className="font-mono text-12 text-tertiary">{t.name}</span>
                          </Space>
                          <div className="text-12 text-secondary">
                            {t.riskNote || meta.desc}
                          </div>
                        </div>
                        <Switch
                          size="small"
                          checked={!!activePolicy.enabled_tools[t.name]}
                          onChange={(checked) =>
                            updateActivePolicy((p) => ({
                              ...p,
                              enabled_tools: { ...p.enabled_tools, [t.name]: checked },
                            }))
                          }
                        />
                      </div>
                    );
                  })}

                  {group.id === 'exec' && (
                    <Space
                      direction="vertical"
                      size={14}
                      style={{
                        width: '100%',
                        marginTop: 12,
                        paddingTop: 12,
                        borderTop: '1px solid var(--border-secondary)',
                      }}
                    >
                      <div>
                        <div className="text-13 fw-500 text-primary" style={{ marginBottom: 6 }}>
                          允许运行的命令
                        </div>
                        <Space size={6} wrap style={{ marginBottom: 8 }}>
                          <span className="text-12 text-secondary">常用快捷添加：</span>
                          {QUICK_COMMANDS.map((cmd) => (
                            <Button key={cmd} size="small" onClick={() => addQuickCommand(cmd)}>
                              + {cmd}
                            </Button>
                          ))}
                        </Space>
                        <Select
                          mode="tags"
                          style={{ width: '100%' }}
                          value={activePolicy.shell_whitelist}
                          placeholder="输入命令后回车添加，留空表示不允许运行任何命令"
                          onChange={(vals) =>
                            updateActivePolicy((p) => ({ ...p, shell_whitelist: vals }))
                          }
                        />
                      </div>

                      <div>
                        <div className="text-13 fw-500 text-primary" style={{ marginBottom: 6 }}>
                          允许启动的后台程序
                        </div>
                        <Select
                          mode="tags"
                          style={{ width: '100%' }}
                          value={activePolicy.proc_whitelist}
                          placeholder="输入程序命令后回车添加，例如 npm run dev"
                          onChange={(vals) =>
                            updateActivePolicy((p) => ({ ...p, proc_whitelist: vals }))
                          }
                        />
                      </div>

                      <div>
                        <div className="text-13 fw-500 text-primary" style={{ marginBottom: 6 }}>
                          额外禁止的关键词（全局生效）
                        </div>
                        <Select
                          mode="tags"
                          style={{ width: '100%' }}
                          value={overview.blocked_command_patterns || []}
                          placeholder="例如 docker rm、npm publish（系统已内置高危删除与提权拦截）"
                          onChange={(vals) =>
                            setOverview({ ...overview, blocked_command_patterns: vals })
                          }
                        />
                      </div>
                    </Space>
                  )}

                  {group.id === 'desktop' && (
                    <Space
                      direction="vertical"
                      size={14}
                      style={{
                        width: '100%',
                        marginTop: 12,
                        paddingTop: 12,
                        borderTop: '1px solid var(--border-secondary)',
                      }}
                    >
                      {(() => {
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
                          updateActivePolicy((p) => ({
                            ...p,
                            desktop_policy: { ...dp, ...patch },
                          }));
                        return (
                          <>
                            <Row gutter={[16, 12]}>
                              <Col xs={24} md={10}>
                                <div className="text-13 fw-500 text-primary" style={{ marginBottom: 6 }}>
                                  最高桌面操控模式（策略上限）
                                </div>
                                <Select
                                  style={{ width: '100%' }}
                                  value={dp.max_mode}
                                  options={[
                                    { value: 'dry_run', label: 'Dry-run（仅预演标注，不注入输入）' },
                                    { value: 'background', label: 'Background（走无障碍接口，不抢鼠标）' },
                                    { value: 'drive', label: 'Drive（允许接管真实键鼠）' },
                                  ]}
                                  onChange={(val: DesktopExecutionMode) => patchDp({ max_mode: val })}
                                />
                              </Col>
                              <Col xs={24} md={7}>
                                <div className="text-13 fw-500 text-primary" style={{ marginBottom: 6 }}>
                                  密码框强制脱敏
                                </div>
                                <Switch
                                  checked={dp.redact_passwords}
                                  checkedChildren="开启"
                                  unCheckedChildren="关闭"
                                  onChange={(v) => patchDp({ redact_passwords: v })}
                                />
                              </Col>
                              <Col xs={24} md={7}>
                                <div className="text-13 fw-500 text-primary" style={{ marginBottom: 6 }}>
                                  允许裸像素坐标点击
                                </div>
                                <Switch
                                  checked={dp.allow_raw_coordinates}
                                  checkedChildren="允许"
                                  unCheckedChildren="仅控件编号"
                                  onChange={(v) => patchDp({ allow_raw_coordinates: v })}
                                />
                              </Col>
                            </Row>

                            <Row gutter={[16, 12]}>
                              <Col xs={24} md={12}>
                                <div className="text-13 fw-500 text-primary" style={{ marginBottom: 6 }}>
                                  允许操作的应用白名单（留空不限）
                                </div>
                                <Select
                                  mode="tags"
                                  style={{ width: '100%' }}
                                  value={dp.allowed_apps}
                                  placeholder="例如 Code.exe、chrome.exe（留空允许非黑名单应用）"
                                  onChange={(vals) => patchDp({ allowed_apps: vals })}
                                />
                              </Col>
                              <Col xs={24} md={12}>
                                <div className="text-13 fw-500 text-primary" style={{ marginBottom: 6 }}>
                                  隐私黑名单（截屏遮罩 &amp; 禁止读取控件）
                                </div>
                                <Select
                                  mode="tags"
                                  style={{ width: '100%' }}
                                  value={dp.excluded_apps}
                                  placeholder="例如 1password、keepass、windows security"
                                  onChange={(vals) => patchDp({ excluded_apps: vals })}
                                />
                              </Col>
                            </Row>

                            <Row gutter={[16, 12]}>
                              <Col xs={24} md={12}>
                                <div className="text-13 fw-500 text-primary" style={{ marginBottom: 6 }}>
                                  拦截的高危快捷键
                                </div>
                                <Select
                                  mode="tags"
                                  style={{ width: '100%' }}
                                  value={dp.blocked_hotkeys}
                                  placeholder="例如 alt+f4、win+l、ctrl+alt+del"
                                  onChange={(vals) => patchDp({ blocked_hotkeys: vals })}
                                />
                              </Col>
                              <Col xs={24} md={12}>
                                <div className="text-13 fw-500 text-primary" style={{ marginBottom: 6 }}>
                                  敏感按钮/操作关键词拦截
                                </div>
                                <Select
                                  mode="tags"
                                  style={{ width: '100%' }}
                                  value={dp.sensitive_action_keywords}
                                  placeholder="例如 删除、支付、转账、delete、pay"
                                  onChange={(vals) => patchDp({ sensitive_action_keywords: vals })}
                                />
                              </Col>
                            </Row>
                          </>
                        );
                      })()}
                    </Space>
                  )}
                </div>
              )}
            </div>
          );
        })}
      </Space>

      <SecurityGuardsSection />

      <ToolGroupsAndPinsSection />

      <SkillsSection />

      <UpstreamMcpSection activePolicy={activePolicy} onUpdatePolicy={updateActivePolicy} />

      <Collapse
        size="small"
        items={[
          {
            key: 'advanced',
            label: '高级限制（最大输出与命令超时）',
            children: (
              <Row gutter={[16, 16]}>
                <Col xs={24} sm={12}>
                  <div className="text-13 fw-500 text-primary" style={{ marginBottom: 6 }}>
                    单次最大输出 (Bytes)
                  </div>
                  <InputNumber
                    min={1024}
                    max={524288}
                    step={4096}
                    style={{ width: '100%' }}
                    value={overview.max_output_bytes}
                    onChange={(v) => setOverview({ ...overview, max_output_bytes: v || 32768 })}
                  />
                </Col>
                <Col xs={24} sm={12}>
                  <div className="text-13 fw-500 text-primary" style={{ marginBottom: 6 }}>
                    命令超时自动结束 (秒)
                  </div>
                  <InputNumber
                    min={1}
                    max={300}
                    style={{ width: '100%' }}
                    value={overview.shell_timeout_secs}
                    onChange={(v) => setOverview({ ...overview, shell_timeout_secs: v || 30 })}
                  />
                </Col>
              </Row>
            ),
          },
        ]}
      />

      {isDirty && (
        <div className="sticky-save-bar">
          <span className="text-13 fw-500 text-primary">
            当前权限方案有未保存的更改
          </span>
          <Space size={8}>
            <Button onClick={handleDiscard} disabled={saving}>
              放弃
            </Button>
            <Button type="primary" icon={<SaveOutlined />} loading={saving} onClick={handleSave}>
              保存方案
            </Button>
          </Space>
        </div>
      )}
    </Space>
  );
};
