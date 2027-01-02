import {
  Button,
  Collapse,
  Input,
  InputNumber,
  Modal,
  Popconfirm,
  Select,
  Space,
  Switch,
  Tooltip,
} from 'antd';
import {
  CheckOutlined,
  CodeOutlined,
  DesktopOutlined,
  EditOutlined,
  EyeOutlined,
  FolderOpenOutlined,
  QuestionCircleOutlined,
  SearchOutlined,
  SettingOutlined,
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
import { Banner, StatusChip } from '../../components/ui';
import { DirBrowserModal } from '../workspaces/DirBrowserModal';
import {
  buildDefaultDesktopPolicy,
  CAPABILITY_GROUPS,
  CapabilityGroupId,
  COMMAND_PRESET_GROUPS,
  COMMON_DEV_COMMANDS,
  PROC_PRESET_COMMANDS,
  TOTAL_CORE_TOOLS,
} from './policyHelpers';
import styles from './tools.module.css';

export interface ToolGroupDef {
  id: string;
  focusId: string;
  icon: React.ReactNode;
  title: string;
  danger?: boolean;
  tools: { name: string; riskNote?: string }[];
}

const GROUP_ICONS: Record<CapabilityGroupId, React.ReactNode> = {
  read: <EyeOutlined />,
  write: <EditOutlined />,
  sys: <SearchOutlined />,
  exec: <CodeOutlined />,
  desktop: <DesktopOutlined />,
};

export const TOOL_GROUPS: ToolGroupDef[] = CAPABILITY_GROUPS.map((g) => ({
  id: g.id,
  focusId: g.focusId,
  icon: GROUP_ICONS[g.id],
  title: g.title,
  danger: g.danger,
  tools: g.tools,
}));

export const TOTAL_TOOLS = TOTAL_CORE_TOOLS;

const DESKTOP_INTERACTIVE_TOOLS = [
  'desktop_screenshot',
  'desktop_clipboard',
  'desktop_open',
  'desktop_launch_app',
  'desktop_close_window',
  'desktop_ui_act',
  'desktop_input',
];

const DESKTOP_MODE_CARDS: {
  mode: DesktopExecutionMode;
  title: string;
  badge?: string;
  desc: string;
}[] = [
  {
    mode: 'dry_run',
    title: '仅看画面与预演',
    desc: '只允许截屏和标出想点哪里，绝不真正点击或按键',
  },
  {
    mode: 'background',
    title: '后台静默点击',
    badge: '推荐',
    desc: '通过无障碍接口点按钮，不抢走你的鼠标指针',
  },
  {
    mode: 'drive',
    title: '接管真实键鼠',
    desc: '允许移动鼠标与按键（你动鼠标即停，双击 Esc 急停）',
  },
];

const COMPACT_ROW_DESC: Record<CapabilityGroupId, string> = {
  read: '浏览目录、读代码与全文搜索',
  write: '改写与新建文件（每次改动自动留档可撤销）',
  sys: '只读查看端口、进程与网络状态',
  exec: '仅允许执行白名单内的命令与程序',
  desktop: '截屏看画面与辅助点击窗口控件',
};

export interface PolicyToolGroupsSectionProps {
  overview: PoliciesOverview;
  activePolicy: PolicyProfile;
  whitelistModalOpen: boolean;
  desktopModalOpen: boolean;
  onWhitelistModalOpenChange: (open: boolean) => void;
  onDesktopModalOpenChange: (open: boolean) => void;
  onUpdatePolicy: (updater: (p: PolicyProfile) => PolicyProfile) => void;
  onUpdateOverview: (next: PoliciesOverview) => void;
}

export function PolicyToolGroupsSection({
  overview,
  activePolicy,
  whitelistModalOpen,
  desktopModalOpen,
  onWhitelistModalOpenChange,
  onDesktopModalOpenChange,
  onUpdatePolicy,
  onUpdateOverview,
}: PolicyToolGroupsSectionProps) {
  const [fineToolsGroupId, setFineToolsGroupId] = useState<CapabilityGroupId | null>(null);
  const [newAppAlias, setNewAppAlias] = useState('');
  const [newAppPath, setNewAppPath] = useState('');
  const [browseAppOpen, setBrowseAppOpen] = useState(false);

  const enabledToolsMap = activePolicy.enabled_tools || {};
  const shellCommands = activePolicy.shell_whitelist || [];
  const procCommands = activePolicy.proc_whitelist || [];

  const dp: DesktopPolicy =
    activePolicy.desktop_policy ||
    buildDefaultDesktopPolicy(activePolicy.level || activePolicy.id);

  const patchDp = (patch: Partial<DesktopPolicy>) =>
    onUpdatePolicy((p) => ({
      ...p,
      desktop_policy: { ...dp, ...patch },
    }));

  const toggleShellCmd = (cmd: string) => {
    onUpdatePolicy((p) => {
      const list = p.shell_whitelist || [];
      const exists = list.includes(cmd);
      return {
        ...p,
        shell_whitelist: exists ? list.filter((c) => c !== cmd) : [...list, cmd],
      };
    });
  };

  const toggleProcCmd = (cmd: string) => {
    onUpdatePolicy((p) => {
      const list = p.proc_whitelist || [];
      const exists = list.includes(cmd);
      return {
        ...p,
        proc_whitelist: exists ? list.filter((c) => c !== cmd) : [...list, cmd],
      };
    });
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
      enabled_tools: {
        ...p.enabled_tools,
        desktop_launch_app: true,
      },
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

  const handleSelectDesktopMode = (mode: DesktopExecutionMode) => {
    onUpdatePolicy((p) => {
      const curDp = p.desktop_policy || buildDefaultDesktopPolicy(p.level || p.id);
      const nextTools = { ...p.enabled_tools };
      nextTools.desktop_windows = true;
      nextTools.desktop_ui_tree = true;
      nextTools.desktop_screenshot = true;
      if (mode === 'dry_run') {
        nextTools.desktop_ui_act = false;
        nextTools.desktop_input = false;
      } else if (mode === 'background') {
        nextTools.desktop_ui_act = true;
        nextTools.desktop_input = false;
      } else {
        nextTools.desktop_ui_act = true;
        nextTools.desktop_input = true;
      }
      return {
        ...p,
        enabled_tools: nextTools,
        desktop_policy: { ...curDp, max_mode: mode },
      };
    });
  };

  const activeFineGroup = fineToolsGroupId
    ? CAPABILITY_GROUPS.find((g) => g.id === fineToolsGroupId) || null
    : null;

  const canRunAnyShell = Boolean(
    enabledToolsMap.shell_exec || enabledToolsMap.term_open || enabledToolsMap.term_send
  );

  return (
    <>
      <div className={styles.switchListSurface}>
        {CAPABILITY_GROUPS.map((group) => {
          const enabledInGroup = group.tools.filter((t) => Boolean(enabledToolsMap[t.name])).length;
          const isDesktopGroup = group.id === 'desktop';
          const desktopInteractiveCount = isDesktopGroup
            ? DESKTOP_INTERACTIVE_TOOLS.filter((name) => Boolean(enabledToolsMap[name])).length
            : 0;
          const masterChecked = isDesktopGroup
            ? desktopInteractiveCount > 0
            : enabledInGroup > 0;
          const isPartial =
            !isDesktopGroup && enabledInGroup > 0 && enabledInGroup < group.tools.length;

          const handleMasterSwitch = (checked: boolean) => {
            if (isDesktopGroup) {
              onUpdatePolicy((p) => {
                const nextTools = { ...p.enabled_tools };
                if (checked) {
                  nextTools.desktop_windows = true;
                  nextTools.desktop_ui_tree = true;
                  nextTools.desktop_screenshot = true;
                  nextTools.desktop_clipboard = true;
                  nextTools.desktop_open = true;
                  nextTools.desktop_ui_act = true;
                  if ((p.desktop_policy?.max_mode || 'dry_run') === 'drive') {
                    nextTools.desktop_input = true;
                  }
                } else {
                  for (const name of DESKTOP_INTERACTIVE_TOOLS) {
                    nextTools[name] = false;
                  }
                }
                const curDp = p.desktop_policy || buildDefaultDesktopPolicy(p.level || p.id);
                return {
                  ...p,
                  enabled_tools: nextTools,
                  desktop_policy:
                    checked && curDp.max_mode === 'dry_run'
                      ? { ...curDp, max_mode: 'background' }
                      : curDp,
                };
              });
              return;
            }

            onUpdatePolicy((p) => {
              const nextTools = { ...p.enabled_tools };
              for (const t of group.tools) {
                nextTools[t.name] = checked;
              }
              const nextShellWhitelist =
                group.id === 'exec' && checked && (p.shell_whitelist?.length || 0) === 0
                  ? [...COMMON_DEV_COMMANDS]
                  : p.shell_whitelist;
              return {
                ...p,
                enabled_tools: nextTools,
                shell_whitelist: nextShellWhitelist,
              };
            });
          };

          const dynamicSubDesc = (() => {
            if (group.id === 'exec') {
              if (!masterChecked) return '当前禁止执行终端命令与后台程序';
              if (canRunAnyShell && shellCommands.length === 0) {
                return '尚未勾选允许的命令，点右侧「白名单」添加';
              }
              const parts = [`已允许 ${shellCommands.length} 个命令`];
              if (procCommands.length > 0) parts.push(`${procCommands.length} 个后台服务`);
              if ((activePolicy.allowed_apps?.length || 0) > 0) {
                parts.push(`${activePolicy.allowed_apps?.length} 个软件`);
              }
              return parts.join(' · ');
            }
            if (isDesktopGroup) {
              if (!masterChecked) return '当前禁止截屏与点击电脑窗口';
              return dp.max_mode === 'drive'
                ? '模式：可接管真实键鼠（双击 Esc 急停）'
                : dp.max_mode === 'background'
                  ? '模式：后台静默点击（不抢鼠标）'
                  : '模式：仅看画面与预演（不点击）';
            }
            return COMPACT_ROW_DESC[group.id];
          })();

          return (
            <div
              key={group.id}
              className={styles.compactCapRow}
              data-focus-id={group.focusId}
            >
              <div className={styles.compactCapLeft}>
                <span
                  className={
                    masterChecked
                      ? `${styles.groupIconBadge} ${styles.groupIconBadgeOn}`
                      : styles.groupIconBadge
                  }
                >
                  {GROUP_ICONS[group.id]}
                </span>

                <div className={styles.compactCapText}>
                  <div className="mb-row-wrap">
                    <span className="mb-text-md mb-fw-600">{group.title}</span>
                    <Tooltip
                      title={
                        <div className="mb-stack-4">
                          <div>{group.plainSummary}</div>
                          <div className="mb-text-xs">{group.safetyNote}</div>
                        </div>
                      }
                    >
                      <QuestionCircleOutlined className={styles.tipIcon} />
                    </Tooltip>
                    {isPartial && (
                      <StatusChip tone="accent">
                        部分 ({enabledInGroup}/{group.tools.length})
                      </StatusChip>
                    )}
                    {group.id === 'exec' && masterChecked && canRunAnyShell && shellCommands.length === 0 && (
                      <StatusChip tone="warning">未选命令</StatusChip>
                    )}
                  </div>
                  <span className="mb-text-xs mb-muted">{dynamicSubDesc}</span>
                </div>
              </div>

              <div className={styles.compactCapRight}>
                {group.id === 'exec' && (
                  <Button
                    size="small"
                    icon={<SettingOutlined />}
                    onClick={() => onWhitelistModalOpenChange(true)}
                  >
                    白名单 ({shellCommands.length})
                  </Button>
                )}

                {isDesktopGroup && (
                  <Button
                    size="small"
                    icon={<SettingOutlined />}
                    onClick={() => onDesktopModalOpenChange(true)}
                  >
                    桌面规则
                  </Button>
                )}

                <Tooltip title={`按需开关该组内的 ${group.tools.length} 个细分功能`}>
                  <Button
                    size="small"
                    type="text"
                    onClick={() => setFineToolsGroupId(group.id)}
                  >
                    细分
                  </Button>
                </Tooltip>

                <Switch
                  checked={masterChecked}
                  aria-label={`开关${group.title}`}
                  onChange={handleMasterSwitch}
                />
              </div>
            </div>
          );
        })}
      </div>

      {/* Modal 1: 命令、后台程序、软件与服务白名单 */}
      <Modal
        open={whitelistModalOpen}
        title="命令与程序白名单"
        onCancel={() => onWhitelistModalOpenChange(false)}
        footer={
          <Button type="primary" onClick={() => onWhitelistModalOpenChange(false)}>
            完成（记得点底部保存）
          </Button>
        }
        width={640}
      >
        <div className="mb-stack-16">
          {!enabledToolsMap.shell_exec && (
            <Banner
              tone="info"
              actions={
                <Button
                  size="small"
                  type="primary"
                  onClick={() =>
                    onUpdatePolicy((p) => ({
                      ...p,
                      enabled_tools: { ...p.enabled_tools, shell_exec: true },
                      shell_whitelist:
                        (p.shell_whitelist?.length || 0) > 0
                          ? p.shell_whitelist
                          : [...COMMON_DEV_COMMANDS],
                    }))
                  }
                >
                  开启运行命令
                </Button>
              }
            >
              当前方案的「运行命令」开关处于关闭状态，开启后下方白名单才会生效。
            </Banner>
          )}

          <div className={styles.configBlock}>
            <div className="mb-row-between">
              <span className="mb-text-sm mb-fw-600">
                允许运行的终端命令（已选 {shellCommands.length} 项）
              </span>
              <div className="mb-row">
                <Button
                  size="small"
                  onClick={() =>
                    onUpdatePolicy((p) => ({
                      ...p,
                      shell_whitelist: Array.from(
                        new Set([...(p.shell_whitelist || []), ...COMMON_DEV_COMMANDS])
                      ),
                    }))
                  }
                >
                  全选开发常用
                </Button>
                {shellCommands.length > 0 && (
                  <Button
                    size="small"
                    onClick={() => onUpdatePolicy((p) => ({ ...p, shell_whitelist: [] }))}
                  >
                    清空
                  </Button>
                )}
              </div>
            </div>

            <div className="mb-stack-8">
              {COMMAND_PRESET_GROUPS.map((cat) => (
                <div key={cat.category} className={styles.presetGroupRow}>
                  <span className={styles.presetCatLabel}>{cat.category}</span>
                  {cat.commands.map((item) => {
                    const active = shellCommands.includes(item.cmd);
                    return (
                      <Tooltip key={item.cmd} title={item.hint}>
                        <button
                          type="button"
                          aria-pressed={active}
                          className={
                            active
                              ? `${styles.cmdToggleChip} ${styles.cmdToggleChipActive}`
                              : styles.cmdToggleChip
                          }
                          onClick={() => toggleShellCmd(item.cmd)}
                        >
                          {active && <CheckOutlined />}
                          <span>{item.cmd}</span>
                        </button>
                      </Tooltip>
                    );
                  })}
                </div>
              ))}
            </div>

            <Select
              mode="tags"
              open={false}
              suffixIcon={null}
              className="mb-w-full"
              value={shellCommands}
              placeholder="输入其他允许的命令名（如 docker、make）后按回车添加"
              onChange={(vals) => onUpdatePolicy((p) => ({ ...p, shell_whitelist: vals }))}
            />
          </div>

          <div className={styles.configBlock}>
            <div className="mb-row-between">
              <span className="mb-text-sm mb-fw-600">
                允许常驻的后台服务（已选 {procCommands.length} 项）
              </span>
              <Tooltip title="用于允许 AI 启动如 npm run dev 等本地开发服务器">
                <QuestionCircleOutlined className={styles.tipIcon} />
              </Tooltip>
            </div>

            <div className={styles.presetGroupRow}>
              {PROC_PRESET_COMMANDS.map((item) => {
                const active = procCommands.includes(item.cmd);
                return (
                  <Tooltip key={item.cmd} title={item.hint}>
                    <button
                      type="button"
                      aria-pressed={active}
                      className={
                        active
                          ? `${styles.cmdToggleChip} ${styles.cmdToggleChipActive}`
                          : styles.cmdToggleChip
                      }
                      onClick={() => toggleProcCmd(item.cmd)}
                    >
                      {active && <CheckOutlined />}
                      <span>{item.cmd}</span>
                    </button>
                  </Tooltip>
                );
              })}
            </div>

            <Select
              mode="tags"
              open={false}
              suffixIcon={null}
              className="mb-w-full"
              value={procCommands}
              placeholder="输入允许后台常驻的程序名后回车"
              onChange={(vals) => onUpdatePolicy((p) => ({ ...p, proc_whitelist: vals }))}
            />
          </div>

          <Collapse
            size="small"
            defaultActiveKey={
              (activePolicy.allowed_apps?.length || 0) > 0 ||
              (activePolicy.allowed_services?.length || 0) > 0
                ? ['more']
                : []
            }
            items={[
              {
                key: 'more',
                label: `更多：桌面软件启动 (${activePolicy.allowed_apps?.length || 0}) · 系统服务 (${activePolicy.allowed_services?.length || 0}) · 命令超时 (${overview.shell_timeout_secs}s)`,
                children: (
                  <div className="mb-stack-12">
                    <div>
                      <div className={styles.fieldLabel}>允许按别名启动的本机桌面软件</div>
                      <div className={styles.appAddRow}>
                        <Input
                          size="small"
                          className={styles.appAliasInput}
                          value={newAppAlias}
                          placeholder="别名，如 chrome"
                          onChange={(e) => setNewAppAlias(e.target.value)}
                        />
                        <Space.Compact size="small" className={styles.appPathCompact}>
                          <Input
                            value={newAppPath}
                            placeholder="点右侧「浏览」选择可执行文件"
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
                          添加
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
                                title={`移除软件「${app.alias}」？`}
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
                      <div className={styles.fieldLabel}>允许启停的本机系统服务名</div>
                      <Select
                        mode="tags"
                        open={false}
                        suffixIcon={null}
                        className="mb-w-full"
                        value={activePolicy.allowed_services || []}
                        placeholder="输入服务名后回车，如 nginx"
                        onChange={(vals) =>
                          onUpdatePolicy((p) => ({ ...p, allowed_services: vals }))
                        }
                      />
                    </div>

                    <div className={styles.fieldGrid2}>
                      <div>
                        <div className={styles.fieldLabel}>命令超时自动结束（秒，全局）</div>
                        <InputNumber
                          min={1}
                          max={300}
                          className="mb-w-full"
                          value={overview.shell_timeout_secs}
                          onChange={(v) =>
                            onUpdateOverview({ ...overview, shell_timeout_secs: v || 30 })
                          }
                        />
                      </div>
                      <div>
                        <div className={styles.fieldLabel}>全局额外禁止的命令关键词</div>
                        <Select
                          mode="tags"
                          open={false}
                          suffixIcon={null}
                          className="mb-w-full"
                          value={overview.blocked_command_patterns || []}
                          placeholder="如 npm publish、docker rm"
                          onChange={(vals) =>
                            onUpdateOverview({ ...overview, blocked_command_patterns: vals })
                          }
                        />
                      </div>
                    </div>
                  </div>
                ),
              },
            ]}
          />
        </div>
      </Modal>

      {/* Modal 2: 桌面操控模式与隐私保护 */}
      <Modal
        open={desktopModalOpen}
        title="桌面操控与隐私保护规则"
        onCancel={() => onDesktopModalOpenChange(false)}
        footer={
          <Button type="primary" onClick={() => onDesktopModalOpenChange(false)}>
            完成（记得点底部保存）
          </Button>
        }
        width={640}
      >
        <div className="mb-stack-16">
          <div className="mb-stack-8">
            <span className="mb-text-sm mb-fw-600">最高允许操作到哪一步？</span>
            <div className={styles.modeRadioGrid} role="radiogroup" aria-label="桌面操控模式">
              {DESKTOP_MODE_CARDS.map((card) => {
                const active = dp.max_mode === card.mode;
                return (
                  <button
                    key={card.mode}
                    type="button"
                    role="radio"
                    aria-checked={active}
                    className={
                      active
                        ? `${styles.modeRadioCard} ${styles.modeRadioCardActive}`
                        : styles.modeRadioCard
                    }
                    onClick={() => handleSelectDesktopMode(card.mode)}
                  >
                    <div className="mb-row-between">
                      <span className="mb-text-sm mb-fw-600">{card.title}</span>
                      {card.badge && <StatusChip tone="accent">{card.badge}</StatusChip>}
                    </div>
                    <span className="mb-text-xs mb-muted">{card.desc}</span>
                  </button>
                );
              })}
            </div>
          </div>

          <div className={styles.fieldGrid2}>
            <div className={styles.guardSwitchRow}>
              <div className="mb-stack-4">
                <span className="mb-text-sm mb-fw-500">密码框强制脱敏</span>
                <span className="mb-text-xs mb-muted">禁止读取任何密码输入框文字</span>
              </div>
              <Switch
                size="small"
                checked={dp.redact_passwords}
                onChange={(v) => patchDp({ redact_passwords: v })}
              />
            </div>
            <div>
              <div className={styles.fieldLabel}>隐私黑名单（截屏自动打码遮挡 & 禁止操作）</div>
              <Select
                mode="tags"
                open={false}
                suffixIcon={null}
                className="mb-w-full"
                value={dp.excluded_apps}
                placeholder="如 1password、keepass"
                onChange={(vals) => patchDp({ excluded_apps: vals })}
              />
            </div>
          </div>

          <Collapse
            size="small"
            defaultActiveKey={
              dp.allow_raw_coordinates || (dp.allowed_apps?.length || 0) > 0 ? ['adv'] : []
            }
            items={[
              {
                key: 'adv',
                label: '高级边界（指定允许操作的软件、高危快捷键与敏感按钮拦截）',
                children: (
                  <div className="mb-stack-12">
                    <div className={styles.fieldGrid2}>
                      <div>
                        <div className={styles.fieldLabel}>仅允许操作指定软件（留空不限）</div>
                        <Select
                          mode="tags"
                          open={false}
                          suffixIcon={null}
                          className="mb-w-full"
                          value={dp.allowed_apps}
                          placeholder="如 Code.exe、chrome.exe"
                          onChange={(vals) => patchDp({ allowed_apps: vals })}
                        />
                      </div>
                      <div className={styles.guardSwitchRow}>
                        <div className="mb-stack-4">
                          <span className="mb-text-sm mb-fw-500">允许裸像素坐标点击</span>
                          <span className="mb-text-xs mb-muted">默认仅按控件编号点击</span>
                        </div>
                        <Switch
                          size="small"
                          checked={dp.allow_raw_coordinates}
                          onChange={(v) => patchDp({ allow_raw_coordinates: v })}
                        />
                      </div>
                    </div>

                    <div className={styles.fieldGrid2}>
                      <div>
                        <div className={styles.fieldLabel}>拦截高危快捷键</div>
                        <Select
                          mode="tags"
                          open={false}
                          suffixIcon={null}
                          className="mb-w-full"
                          value={dp.blocked_hotkeys}
                          placeholder="如 alt+f4、win+l"
                          onChange={(vals) => patchDp({ blocked_hotkeys: vals })}
                        />
                      </div>
                      <div>
                        <div className={styles.fieldLabel}>拦截敏感按钮文字</div>
                        <Select
                          mode="tags"
                          open={false}
                          suffixIcon={null}
                          className="mb-w-full"
                          value={dp.sensitive_action_keywords}
                          placeholder="如 删除、支付、转账"
                          onChange={(vals) => patchDp({ sensitive_action_keywords: vals })}
                        />
                      </div>
                    </div>
                  </div>
                ),
              },
            ]}
          />
        </div>
      </Modal>

      {/* Modal 3: 细分底层工具开关 */}
      <Modal
        open={Boolean(activeFineGroup)}
        title={activeFineGroup ? `细分功能开关 · ${activeFineGroup.title}` : '细分功能开关'}
        onCancel={() => setFineToolsGroupId(null)}
        footer={
          <Button type="primary" onClick={() => setFineToolsGroupId(null)}>
            完成
          </Button>
        }
        width={560}
      >
        {activeFineGroup && (
          <div className="mb-stack-12">
            <div className="mb-row-between">
              <span className="mb-text-xs mb-muted">
                一般无需逐项调整；仅在你想单独禁用其中某一个动作时使用。
              </span>
              <div className="mb-row">
                <Button
                  size="small"
                  onClick={() =>
                    onUpdatePolicy((p) => {
                      const nextTools = { ...p.enabled_tools };
                      for (const t of activeFineGroup.tools) nextTools[t.name] = true;
                      return { ...p, enabled_tools: nextTools };
                    })
                  }
                >
                  全开
                </Button>
                <Button
                  size="small"
                  onClick={() =>
                    onUpdatePolicy((p) => {
                      const nextTools = { ...p.enabled_tools };
                      for (const t of activeFineGroup.tools) nextTools[t.name] = false;
                      return { ...p, enabled_tools: nextTools };
                    })
                  }
                >
                  全关
                </Button>
              </div>
            </div>

            <div className={styles.fineModalList}>
              {activeFineGroup.tools.map((t) => {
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
                      checked={Boolean(enabledToolsMap[t.name])}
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
          </div>
        )}
      </Modal>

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
    </>
  );
}
