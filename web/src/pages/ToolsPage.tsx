import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Button, Modal, Popconfirm, Switch, Tooltip, message } from 'antd';
import {
  AppstoreOutlined,
  BookOutlined,
  ReloadOutlined,
  SafetyCertificateOutlined,
  SafetyOutlined,
} from '@ant-design/icons';
import {
  OAuthClientItem,
  PoliciesOverview,
  PolicyProfile,
  TokenItem,
  WorkspaceItem,
  apiFetch,
} from '../api';
import {
  SecurityGuardsSaveBridge,
  SecurityGuardsSection,
} from '../components/SecurityGuardsSection';
import { ToolGroupsAndPinsSection } from '../components/ToolGroupsAndPinsSection';
import {
  EmptyState,
  ListSkeleton,
  PageHeader,
  StickySaveBar,
} from '../components/ui';
import { focusElementById, useNavigation } from '../utils/navigation';
import { useResponsive } from '../utils/responsive';
import { getPolicyDisplayName } from '../utils/terminology';
import { buildRecommendedPolicyReset } from './tools/policyHelpers';
import { PolicySchemesOverview } from './tools/PolicySchemesOverview';
import { PolicyToolGroupsSection, TOOL_GROUPS } from './tools/PolicyToolGroupsSection';
import { SkillsSection } from './tools/SkillsSection';
import styles from './tools/tools.module.css';

type PolicyTabKey = 'schemes' | 'guards' | 'skills' | 'pins';

interface PolicyNavGroup {
  title: string;
  items: {
    key: PolicyTabKey;
    label: string;
    icon: React.ReactNode;
  }[];
}

const NAV_GROUPS: PolicyNavGroup[] = [
  {
    title: '权限与安全',
    items: [
      { key: 'schemes', label: '三档方案', icon: <SafetyOutlined /> },
      { key: 'guards', label: '安全与审批', icon: <SafetyCertificateOutlined /> },
    ],
  },
  {
    title: '进阶配置',
    items: [
      { key: 'skills', label: '全局 Skills', icon: <BookOutlined /> },
      { key: 'pins', label: '场景裁剪', icon: <AppstoreOutlined /> },
    ],
  },
];

function normalizePolicyTab(raw?: string, focus?: string): PolicyTabKey {
  if (focus && TOOL_GROUPS.some((g) => g.focusId === focus)) {
    return 'schemes';
  }
  if (raw === 'guards') return 'guards';
  if (raw === 'skills') return 'skills';
  if (raw === 'pins') return 'pins';
  return 'schemes';
}

export function ToolsPage() {
  const { params, navigate, status, setGlobalWriteMode, resumeAllAI } = useNavigation();
  const { isMobile } = useResponsive();

  const activeTab = normalizePolicyTab(params.tab, params.focus);

  const [overview, setOverview] = useState<PoliciesOverview | null>(null);
  const [originalSnapshot, setOriginalSnapshot] = useState<string>('');
  const [tokens, setTokens] = useState<TokenItem[]>([]);
  const [oauthClients, setOAuthClients] = useState<OAuthClientItem[]>([]);
  const [workspaces, setWorkspaces] = useState<WorkspaceItem[]>([]);
  const [activeId, setActiveId] = useState<string>('medium');

  const [selfCheckOpen, setSelfCheckOpen] = useState(false);
  const [whitelistModalOpen, setWhitelistModalOpen] = useState(false);
  const [desktopModalOpen, setDesktopModalOpen] = useState(false);

  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [switchingGlobalMode, setSwitchingGlobalMode] = useState(false);

  const [guardsDirty, setGuardsDirty] = useState(false);
  const [pendingApprovalsCount, setPendingApprovalsCount] = useState(0);
  const [tamperedPinsCount, setTamperedPinsCount] = useState(0);
  const guardsBridgeRef = useRef<SecurityGuardsSaveBridge | null>(null);

  // Legacy `#/policies?tab=upstream` seamlessly redirects to `插件中心 -> 外部 MCP`
  useEffect(() => {
    if (params.tab === 'upstream') {
      navigate('plugins', { tab: 'mcp' });
    }
  }, [params.tab, navigate]);

  const load = useCallback(async () => {
    setLoading(true);
    setLoadError(null);
    try {
      const [polData, tokData, oaData, wsData, approvalsData, pinsData] = await Promise.all([
        apiFetch<PoliciesOverview>('/api/admin/policies'),
        apiFetch<TokenItem[]>('/api/admin/tokens'),
        apiFetch<OAuthClientItem[]>('/api/admin/oauth-clients').catch(() => []),
        apiFetch<WorkspaceItem[]>('/api/admin/workspaces').catch(() => []),
        apiFetch<{ pending?: unknown[] }>('/api/admin/approvals').catch(() => ({ pending: [] })),
        apiFetch<{ tampered_count?: number }>('/api/admin/security/tool-pins').catch(() => ({
          tampered_count: 0,
        })),
      ]);
      setOverview(polData);
      setOriginalSnapshot(JSON.stringify(polData));
      setTokens(tokData);
      setOAuthClients(oaData);
      setWorkspaces(wsData);
      setPendingApprovalsCount(
        Array.isArray(approvalsData?.pending) ? approvalsData.pending.length : 0
      );
      setTamperedPinsCount(pinsData?.tampered_count || 0);
      if (polData.policies.length > 0 && !polData.policies.some((p) => p.id === activeId)) {
        const preferred =
          polData.policies.find((p) => p.id === 'medium') || polData.policies[0];
        setActiveId(preferred.id);
      }
    } catch (e: unknown) {
      setLoadError(e instanceof Error ? e.message : '加载权限方案失败');
    } finally {
      setLoading(false);
    }
  }, [activeId]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    if (params.policy) {
      setActiveId(params.policy);
    }
    if (params.focus) {
      focusElementById(params.focus);
      if (params.focus === 'policy-group-exec') {
        setWhitelistModalOpen(true);
      }
    }
  }, [params.policy, params.focus]);

  const isPolicyDirty = useMemo(() => {
    if (!overview || !originalSnapshot) return false;
    return JSON.stringify(overview) !== originalSnapshot;
  }, [overview, originalSnapshot]);

  const activePolicy = overview?.policies.find((p) => p.id === activeId) || overview?.policies[0];

  const handleSelectTab = (nextTab: PolicyTabKey) => {
    if (nextTab === activeTab) return;
    if (activeTab === 'guards' && guardsDirty) {
      Modal.confirm({
        title: '安全与审批有未保存的更改',
        content: '离开此页签前，是否放弃尚未保存的安全更改？',
        okText: '放弃并切换',
        cancelText: '留下先保存',
        onOk: () => {
          guardsBridgeRef.current?.discard();
          setGuardsDirty(false);
          navigate('policies', { tab: nextTab, policy: activePolicy?.id });
        },
      });
      return;
    }
    navigate('policies', {
      tab: nextTab === 'schemes' ? undefined : nextTab,
      policy: activePolicy?.id,
    });
  };

  const handleSelectPolicy = (nextId: string) => {
    if (nextId === activeId) return;
    if (isPolicyDirty) {
      Modal.confirm({
        title: '当前方案有尚未保存的更改',
        content: '切换权限方案前，是否先放弃当前方案未保存的更改？',
        okText: '放弃并切换',
        cancelText: '留下继续编辑',
        onOk: () => {
          if (originalSnapshot) {
            setOverview(JSON.parse(originalSnapshot) as PoliciesOverview);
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

  const handleResetRecommended = () => {
    if (!activePolicy) return;
    updateActivePolicy((p) => buildRecommendedPolicyReset(p));
    message.info(
      `已将「${getPolicyDisplayName(activePolicy.id, activePolicy.name)}」恢复为推荐默认，点底部「保存更改」生效`
    );
  };

  const handleToggleGlobalWrite = async (allowWrite: boolean) => {
    setSwitchingGlobalMode(true);
    try {
      await setGlobalWriteMode(allowWrite ? 'readwrite' : 'readonly');
    } finally {
      setSwitchingGlobalMode(false);
    }
  };

  const handleSaveAll = async () => {
    setSaving(true);
    try {
      if (isPolicyDirty && overview && activePolicy) {
        await apiFetch(`/api/admin/policies/${encodeURIComponent(activePolicy.id)}`, {
          method: 'PUT',
          body: JSON.stringify({
            name: activePolicy.name,
            description: activePolicy.description,
            enabled_tools: activePolicy.enabled_tools,
            shell_whitelist: activePolicy.shell_whitelist,
            proc_whitelist: activePolicy.proc_whitelist,
            allowed_apps: activePolicy.allowed_apps || [],
            allowed_services: activePolicy.allowed_services || [],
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
        message.success(
          `权限方案「${getPolicyDisplayName(activePolicy.id, activePolicy.name)}」已保存`
        );
      }

      if (guardsDirty && guardsBridgeRef.current) {
        await guardsBridgeRef.current.save();
      }
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存失败');
    } finally {
      setSaving(false);
    }
  };

  const handleDiscardAll = () => {
    if (isPolicyDirty && originalSnapshot) {
      setOverview(JSON.parse(originalSnapshot) as PoliciesOverview);
    }
    if (guardsDirty && guardsBridgeRef.current) {
      guardsBridgeRef.current.discard();
      setGuardsDirty(false);
    }
  };

  if (loadError) {
    return (
      <div className="mb-stack-16">
        <PageHeader title="权限方案" description="为不同 AI 连接选择权限档位。" />
        <div className="mb-surface">
          <EmptyState
            error
            title="加载权限方案失败"
            description={loadError}
            onRetry={() => void load()}
          />
        </div>
      </div>
    );
  }

  if (loading && !overview) {
    return (
      <div className="mb-stack-16">
        <PageHeader title="权限方案" description="为不同 AI 连接选择权限档位。" />
        <ListSkeleton rows={5} />
      </div>
    );
  }

  if (!overview || !activePolicy) return null;

  const activePolicyLabel = getPolicyDisplayName(activePolicy.id, activePolicy.name);
  const allowWrite = status?.mode === 'readwrite';
  const paused = Boolean(status?.kill_switch);
  const dirtyParts = [
    isPolicyDirty && `方案「${activePolicyLabel}」`,
    guardsDirty && '安全与审批',
  ].filter(Boolean) as string[];

  return (
    <div className="mb-stack-16">
      <PageHeader
        title="权限方案"
        description="点选三档方案，开关对应能力；外部 MCP 服务请在「插件中心 → 外部 MCP」管理。"
        actions={
          paused ? (
            <Button size="small" type="primary" onClick={() => void resumeAllAI()}>
              恢复所有 AI
            </Button>
          ) : (
            <Tooltip title="全局总闸关闭时，所有方案均处于只读保护状态，无法改文件或跑命令">
              <div className="mb-row">
                <span className="mb-text-xs mb-muted">全局允许修改</span>
                <Switch
                  size="small"
                  checked={allowWrite}
                  loading={switchingGlobalMode}
                  aria-label="全局允许 AI 修改"
                  onChange={(c) => void handleToggleGlobalWrite(c)}
                />
              </div>
            </Tooltip>
          )
        }
      />

      <div className={styles.policiesLayout}>
        {isMobile ? (
          <div className={styles.mobileNavStrip} role="tablist" aria-label="权限方案分组">
            {NAV_GROUPS.flatMap((g) => g.items).map((item) => {
              const active = item.key === activeTab;
              const badgeCount =
                item.key === 'guards'
                  ? pendingApprovalsCount
                  : item.key === 'pins'
                    ? tamperedPinsCount
                    : 0;
              return (
                <button
                  key={item.key}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  className={
                    active
                      ? `${styles.mobileChip} ${styles.mobileChipActive}`
                      : styles.mobileChip
                  }
                  onClick={() => handleSelectTab(item.key)}
                >
                  <span>{item.label}</span>
                  {badgeCount > 0 && <span className={styles.navCountBadge}>{badgeCount}</span>}
                </button>
              );
            })}
          </div>
        ) : (
          <aside className={styles.sideNav} aria-label="权限方案二级导航">
            {NAV_GROUPS.map((g) => (
              <div key={g.title} className={styles.navGroup}>
                <div className={styles.navGroupTitle}>{g.title}</div>
                {g.items.map((item) => {
                  const active = item.key === activeTab;
                  const badgeCount =
                    item.key === 'guards'
                      ? pendingApprovalsCount
                      : item.key === 'pins'
                        ? tamperedPinsCount
                        : 0;
                  const hasDirtyDot =
                    (item.key === 'schemes' && isPolicyDirty) ||
                    (item.key === 'guards' && guardsDirty);
                  return (
                    <button
                      key={item.key}
                      type="button"
                      className={
                        active ? `${styles.navItem} ${styles.navItemActive}` : styles.navItem
                      }
                      onClick={() => handleSelectTab(item.key)}
                    >
                      <span className={styles.navItemMain}>
                        {item.icon}
                        <span>{item.label}</span>
                      </span>
                      {badgeCount > 0 ? (
                        <span className={styles.navCountBadge}>{badgeCount}</span>
                      ) : hasDirtyDot ? (
                        <span className={styles.navDirtyDot} title="有未保存更改" />
                      ) : null}
                    </button>
                  );
                })}
              </div>
            ))}
          </aside>
        )}

        <div className={styles.contentCol}>
          {activeTab === 'schemes' && (
            <>
              <PolicySchemesOverview
                policies={overview.policies}
                activePolicy={activePolicy}
                tokens={tokens}
                oauthClients={oauthClients}
                workspaces={workspaces}
                status={status}
                selfCheckOpen={selfCheckOpen}
                onOpenSelfCheck={() => setSelfCheckOpen(true)}
                onCloseSelfCheck={() => setSelfCheckOpen(false)}
                onSelectPolicy={handleSelectPolicy}
                onToggleGlobalWrite={(allow) => void handleToggleGlobalWrite(allow)}
                onResumeAllAI={() => void resumeAllAI()}
                onNavigate={navigate}
                onUpdatePolicy={updateActivePolicy}
                onOpenWhitelistModal={() => setWhitelistModalOpen(true)}
                onOpenDesktopModal={() => setDesktopModalOpen(true)}
              />

              <div className="mb-stack-12">
                <div className={styles.sectionHeadCompact}>
                  <span className="mb-section-title">「{activePolicyLabel}」包含的能力</span>
                  <div className="mb-row">
                    <Button
                      size="small"
                      type="link"
                      onClick={() => navigate('plugins', { tab: 'mcp' })}
                    >
                      外部 MCP 权限 →
                    </Button>
                    <Popconfirm
                      title={`将「${activePolicyLabel}」恢复为推荐默认设置？`}
                      description="点底部「保存更改」后才会真正写入。"
                      okText="恢复默认"
                      cancelText="取消"
                      onConfirm={handleResetRecommended}
                    >
                      <Button size="small" icon={<ReloadOutlined />}>
                        恢复默认
                      </Button>
                    </Popconfirm>
                  </div>
                </div>

                <PolicyToolGroupsSection
                  overview={overview}
                  activePolicy={activePolicy}
                  whitelistModalOpen={whitelistModalOpen}
                  desktopModalOpen={desktopModalOpen}
                  onWhitelistModalOpenChange={setWhitelistModalOpen}
                  onDesktopModalOpenChange={setDesktopModalOpen}
                  onUpdatePolicy={updateActivePolicy}
                  onUpdateOverview={setOverview}
                />
              </div>
            </>
          )}

          {activeTab === 'guards' && (
            <SecurityGuardsSection
              unifiedSave
              onDirtyChange={setGuardsDirty}
              onPendingCountChange={setPendingApprovalsCount}
              registerSaveBridge={(bridge) => {
                guardsBridgeRef.current = bridge;
              }}
            />
          )}

          {activeTab === 'skills' && <SkillsSection />}

          {activeTab === 'pins' && (
            <ToolGroupsAndPinsSection onTamperedCountChange={setTamperedPinsCount} />
          )}
        </div>
      </div>

      <StickySaveBar
        open={dirtyParts.length > 0}
        count={dirtyParts.length}
        summary={`尚未保存：${dirtyParts.join('、')}`}
        saveText="保存更改"
        saving={saving}
        onSave={() => void handleSaveAll()}
        onDiscard={handleDiscardAll}
      />
    </div>
  );
}
