import { useState } from 'react';
import { Button, Modal, Tooltip } from 'antd';
import {
  CheckCircleOutlined,
  CloseCircleOutlined,
  DesktopOutlined,
  EditOutlined,
  ExperimentOutlined,
  EyeOutlined,
  QuestionCircleOutlined,
  ThunderboltOutlined,
  WarningOutlined,
} from '@ant-design/icons';
import type { OAuthClientItem, PolicyProfile, ServerStatus, TokenItem, WorkspaceItem } from '../../api';
import { StatusChip } from '../../components/ui';
import { getPolicyDisplayName } from '../../utils/terminology';
import {
  COMMON_DEV_COMMANDS,
  POLICY_SCENE_META,
  SimFixAction,
  SimScenarioId,
  simulatePermissionCheck,
  summarizePolicyCapabilities,
} from './policyHelpers';
import styles from './tools.module.css';

export interface PolicySchemesOverviewProps {
  policies: PolicyProfile[];
  activePolicy: PolicyProfile;
  tokens: TokenItem[];
  oauthClients: OAuthClientItem[];
  workspaces: WorkspaceItem[];
  status: ServerStatus | null;
  selfCheckOpen: boolean;
  onCloseSelfCheck: () => void;
  onOpenSelfCheck: () => void;
  onSelectPolicy: (policyId: string) => void;
  onToggleGlobalWrite: (allowWrite: boolean) => void;
  onResumeAllAI: () => void;
  onNavigate: (target: string, params?: Record<string, string | undefined>) => void;
  onUpdatePolicy: (updater: (p: PolicyProfile) => PolicyProfile) => void;
  onOpenWhitelistModal: () => void;
  onOpenDesktopModal: () => void;
}

const SIM_SCENARIOS: { id: SimScenarioId; label: string; icon: React.ReactNode }[] = [
  { id: 'read_code', label: '看代码与搜索', icon: <EyeOutlined /> },
  { id: 'edit_file', label: '修改文件', icon: <EditOutlined /> },
  { id: 'run_cmd', label: '跑命令 (git / npm)', icon: <ThunderboltOutlined /> },
  { id: 'control_desktop', label: '点击桌面窗口', icon: <DesktopOutlined /> },
];

const SHORT_CARD_DESC: Record<string, string> = {
  low: '只读代码与查电脑状态，绝不改文件或跑命令',
  medium: '可改项目文件（自动备份可撤销），按需跑命令',
  full: '开放文件读写、白名单命令终端与受控桌面操作',
};

export function PolicySchemesOverview({
  policies,
  activePolicy,
  tokens,
  oauthClients,
  workspaces,
  status,
  selfCheckOpen,
  onCloseSelfCheck,
  onOpenSelfCheck,
  onSelectPolicy,
  onToggleGlobalWrite,
  onResumeAllAI,
  onNavigate,
  onUpdatePolicy,
  onOpenWhitelistModal,
  onOpenDesktopModal,
}: PolicySchemesOverviewProps) {
  const [simScenario, setSimScenario] = useState<SimScenarioId>('edit_file');

  const paused = Boolean(status?.kill_switch);
  const globalMode: 'readonly' | 'readwrite' =
    status?.mode === 'readwrite' ? 'readwrite' : 'readonly';

  const activeTokens = tokens.filter((t) => !t.revoked);
  const activePolicyLabel = getPolicyDisplayName(activePolicy.id, activePolicy.name);

  const simResult = simulatePermissionCheck({
    scenario: simScenario,
    paused,
    globalMode,
    workspaces,
    policy: activePolicy,
    policyLabel: activePolicyLabel,
  });

  const handleSimFix = (action: SimFixAction) => {
    if (action === 'resume_ai') {
      onResumeAllAI();
      return;
    }
    if (action === 'enable_global') {
      onToggleGlobalWrite(true);
      return;
    }
    if (action === 'go_folders') {
      onCloseSelfCheck();
      onNavigate('folders');
      return;
    }
    if (action === 'enable_read') {
      onUpdatePolicy((p) => ({
        ...p,
        enabled_tools: {
          ...p.enabled_tools,
          workspace_list: true,
          fs_tree: true,
          fs_read: true,
          fs_read_batch: true,
          fs_search: true,
          fs_batch_search: true,
          fs_quick_outline: true,
        },
      }));
      return;
    }
    if (action === 'enable_write') {
      onUpdatePolicy((p) => ({
        ...p,
        enabled_tools: {
          ...p.enabled_tools,
          fs_patch: true,
          fs_write: true,
          fs_apply_edits: true,
          fs_move: true,
          fs_delete: true,
          task_create: true,
          task_update: true,
        },
      }));
      return;
    }
    if (action === 'enable_exec_with_cmds') {
      onUpdatePolicy((p) => ({
        ...p,
        enabled_tools: {
          ...p.enabled_tools,
          shell_exec: true,
        },
        shell_whitelist:
          (p.shell_whitelist?.length || 0) > 0 ? p.shell_whitelist : [...COMMON_DEV_COMMANDS],
      }));
      return;
    }
    if (action === 'add_common_cmds') {
      onUpdatePolicy((p) => ({
        ...p,
        shell_whitelist: Array.from(
          new Set([...(p.shell_whitelist || []), ...COMMON_DEV_COMMANDS])
        ),
      }));
      onCloseSelfCheck();
      onOpenWhitelistModal();
      return;
    }
    if (action === 'enable_desktop_bg') {
      onUpdatePolicy((p) => ({
        ...p,
        enabled_tools: {
          ...p.enabled_tools,
          desktop_windows: true,
          desktop_ui_tree: true,
          desktop_screenshot: true,
          desktop_ui_act: true,
        },
        desktop_policy: {
          max_mode: 'background',
          allowed_apps: p.desktop_policy?.allowed_apps || [],
          excluded_apps: p.desktop_policy?.excluded_apps || [
            '1password',
            'keepass',
            'bitwarden',
            'windows security',
            'mcp-server-box',
          ],
          redact_passwords: p.desktop_policy?.redact_passwords ?? true,
          allow_raw_coordinates: p.desktop_policy?.allow_raw_coordinates ?? false,
          blocked_hotkeys: p.desktop_policy?.blocked_hotkeys || ['alt+f4', 'win+l', 'ctrl+alt+del'],
          sensitive_action_keywords: p.desktop_policy?.sensitive_action_keywords || [
            '删除',
            '支付',
            '转账',
            'delete',
            'pay',
          ],
        },
      }));
      onCloseSelfCheck();
      onOpenDesktopModal();
    }
  };

  return (
    <>
      <div className={styles.sectionHeadCompact}>
        <div className="mb-row">
          <span className="mb-section-title">选择方案</span>
          <Tooltip
            title={
              <div className="mb-stack-4">
                <div className="mb-fw-600">AI 动作生效三道门：</div>
                <div>1. 左下角或右上角「允许 AI 修改」总开关已开启</div>
                <div>2. 目标目录已添加到「项目」且设为可修改</div>
                <div>3. 该 AI 连接绑定的方案开启了对应能力</div>
              </div>
            }
          >
            <QuestionCircleOutlined className={styles.tipIcon} />
          </Tooltip>
        </div>
        <Button size="small" icon={<ExperimentOutlined />} onClick={onOpenSelfCheck}>
          生效自检
        </Button>
      </div>

      <div className={styles.policyGrid}>
        {policies.map((p) => {
          const friendly = getPolicyDisplayName(p.id, p.name);
          const scene = POLICY_SCENE_META[p.id];
          const summaryRows = summarizePolicyCapabilities(p);
          const tokenUsed = activeTokens.filter((t) => t.policy_id === p.id).length;
          const oauthUsed = oauthClients.filter((c) => c.default_policy_id === p.id).length;
          const usedBy = tokenUsed + oauthUsed;
          const isSelected = p.id === activePolicy.id;
          const chipTone =
            p.id === 'full' || p.level === 'full'
              ? 'warning'
              : p.id === 'medium' || p.level === 'medium'
                ? 'accent'
                : 'neutral';

          return (
            <div
              key={p.id}
              role="button"
              tabIndex={0}
              aria-pressed={isSelected}
              className={
                isSelected
                  ? `${styles.policyCard} ${styles.policyCardActive}`
                  : styles.policyCard
              }
              onClick={() => onSelectPolicy(p.id)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault();
                  onSelectPolicy(p.id);
                }
              }}
            >
              <div className="mb-stack-8">
                <div className="mb-row-between">
                  <div className="mb-row">
                    <span className="mb-section-title mb-nowrap">{friendly}</span>
                    {scene && <StatusChip tone={chipTone}>{scene.badge}</StatusChip>}
                  </div>
                  <Tooltip title={scene ? scene.audience : p.description}>
                    <QuestionCircleOutlined className={styles.tipIcon} />
                  </Tooltip>
                </div>

                <div className="mb-text-xs mb-muted">
                  {SHORT_CARD_DESC[p.id] || p.description}
                </div>

                <div className={styles.capPillWrap}>
                  {summaryRows.map((row) => {
                    const pillCls =
                      row.state === 'on'
                        ? `${styles.capMiniPill} ${styles.capMiniPillOn}`
                        : row.state === 'partial'
                          ? `${styles.capMiniPill} ${styles.capMiniPillPartial}`
                          : row.state === 'warn'
                            ? `${styles.capMiniPill} ${styles.capMiniPillWarn}`
                            : styles.capMiniPill;
                    const mark =
                      row.state === 'on'
                        ? '✓'
                        : row.state === 'partial'
                          ? '◐'
                          : row.state === 'warn'
                            ? '!'
                            : '✕';
                    return (
                      <Tooltip key={row.id} title={`${row.label}：${row.statusText}`}>
                        <span className={pillCls}>
                          {mark} {row.label}
                        </span>
                      </Tooltip>
                    );
                  })}
                </div>
              </div>

              <div className={styles.cardFootCompact}>
                <span className="mb-text-xs mb-tertiary mb-tabular">
                  {usedBy > 0 ? `${usedBy} 个连接在用` : '暂无连接使用'}
                </span>
                <Button
                  type="link"
                  size="small"
                  onClick={(e) => {
                    e.stopPropagation();
                    onNavigate('connections', { policy: p.id });
                  }}
                >
                  查看 →
                </Button>
              </div>
            </div>
          );
        })}
      </div>

      <Modal
        open={selfCheckOpen}
        title={`权限生效自检 ·「${activePolicyLabel}」方案`}
        onCancel={onCloseSelfCheck}
        footer={<Button onClick={onCloseSelfCheck}>关闭</Button>}
        width={640}
      >
        <div className="mb-stack-12">
          <div className="mb-text-xs mb-muted">
            点选一个常见动作，检查当前「全局总开关 → 项目文件夹 → {activePolicyLabel}方案」三道门是否全部放行：
          </div>

          <div className={styles.simScenarioBar} role="tablist" aria-label="权限实时自检场景">
            {SIM_SCENARIOS.map((sc) => {
              const active = simScenario === sc.id;
              return (
                <button
                  key={sc.id}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  className={
                    active
                      ? `${styles.simScenarioBtn} ${styles.simScenarioBtnActive}`
                      : styles.simScenarioBtn
                  }
                  onClick={() => setSimScenario(sc.id)}
                >
                  {sc.icon}
                  <span>{sc.label}</span>
                </button>
              );
            })}
          </div>

          <div
            className={`${styles.simResultBox} ${
              simResult.allowed ? styles.simResultPass : styles.simResultBlock
            }`}
          >
            <div className="mb-row-between">
              <div className="mb-row">
                {simResult.allowed ? (
                  <CheckCircleOutlined className="mb-success" />
                ) : (
                  <WarningOutlined className="mb-warning" />
                )}
                <span className="mb-text-sm mb-fw-600">{simResult.headline}</span>
              </div>
              {simResult.fixAction && simResult.fixLabel && (
                <Button
                  size="small"
                  type="primary"
                  onClick={() => handleSimFix(simResult.fixAction!)}
                >
                  {simResult.fixLabel}
                </Button>
              )}
            </div>

            <div className={styles.simGatesRow}>
              {simResult.gates.map((g) => (
                <div key={g.step} className={styles.simGateCell}>
                  <div className="mb-row-between">
                    <span className="mb-text-xs mb-tertiary">{g.step}</span>
                    {g.passed ? (
                      <span className="mb-text-xs mb-success mb-fw-500">
                        <CheckCircleOutlined /> 放行
                      </span>
                    ) : (
                      <span className="mb-text-xs mb-danger mb-fw-500">
                        <CloseCircleOutlined /> 拦下
                      </span>
                    )}
                  </div>
                  <div className="mb-text-xs mb-fw-500">{g.label}</div>
                  <div className="mb-text-xs mb-muted">{g.note}</div>
                </div>
              ))}
            </div>
          </div>
        </div>
      </Modal>
    </>
  );
}
