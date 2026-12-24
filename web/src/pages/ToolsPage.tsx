import { useCallback, useEffect, useMemo, useState } from 'react';
import { Button, Collapse, InputNumber, Modal, Tooltip, message } from 'antd';
import { OAuthClientItem, PoliciesOverview, PolicyProfile, TokenItem, apiFetch } from '../api';
import { SecurityGuardsSection } from '../components/SecurityGuardsSection';
import { ToolGroupsAndPinsSection } from '../components/ToolGroupsAndPinsSection';
import {
  EmptyState,
  ListSkeleton,
  PageHeader,
  Section,
  StatusChip,
  StickySaveBar,
} from '../components/ui';
import { useNavigation } from '../utils/navigation';
import { POLICY_FRIENDLY_DESC, getPolicyDisplayName } from '../utils/terminology';
import {
  PolicyToolGroupsSection,
  TOOL_GROUPS,
  TOTAL_TOOLS,
} from './tools/PolicyToolGroupsSection';
import { SkillsSection } from './tools/SkillsSection';
import { UpstreamMcpSection } from './tools/UpstreamMcpSection';
import styles from './tools/tools.module.css';

export function ToolsPage() {
  const { params, navigate } = useNavigation();

  const [overview, setOverview] = useState<PoliciesOverview | null>(null);
  const [originalSnapshot, setOriginalSnapshot] = useState<string>('');
  const [tokens, setTokens] = useState<TokenItem[]>([]);
  const [oauthClients, setOAuthClients] = useState<OAuthClientItem[]>([]);
  const [activeId, setActiveId] = useState<string>('low');
  const [expandedGroups, setExpandedGroups] = useState<Record<string, boolean>>({});
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    setLoadError(null);
    try {
      const [polData, tokData, oaData] = await Promise.all([
        apiFetch<PoliciesOverview>('/api/admin/policies'),
        apiFetch<TokenItem[]>('/api/admin/tokens'),
        apiFetch<OAuthClientItem[]>('/api/admin/oauth-clients').catch(() => []),
      ]);
      setOverview(polData);
      setOriginalSnapshot(JSON.stringify(polData));
      setTokens(tokData);
      setOAuthClients(oaData);
      if (polData.policies.length > 0 && !polData.policies.some((p) => p.id === activeId)) {
        setActiveId(polData.policies[0].id);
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
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存失败');
    } finally {
      setSaving(false);
    }
  };

  const handleDiscard = () => {
    if (originalSnapshot) {
      setOverview(JSON.parse(originalSnapshot) as PoliciesOverview);
    }
  };

  if (loadError) {
    return (
      <div className="mb-stack-16">
        <PageHeader title="权限方案" description="预设三档权限方案，点击卡片调整每档包含的能力。" />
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
        <PageHeader title="权限方案" description="预设三档权限方案，点击卡片调整每档包含的能力。" />
        <ListSkeleton rows={4} />
      </div>
    );
  }

  if (!overview || !activePolicy) return null;

  return (
    <div className="mb-stack-24">
      <PageHeader
        title="权限方案"
        description="规定 AI 可以使用哪些能力。实际生效时，修改与命令还受左侧「允许 AI 修改」总开关和文件夹权限约束。"
      />

      <Section title="三档预设方案" description="点击任一方案在下方精细开关工具、命令与桌面边界。">
        <div className={styles.policyGrid}>
          {overview.policies.map((p) => {
            const friendly = getPolicyDisplayName(p.id, p.name);
            const desc = POLICY_FRIENDLY_DESC[p.id] || p.description;
            const tokenUsed = tokens.filter((t) => !t.revoked && t.policy_id === p.id).length;
            const oauthUsed = oauthClients.filter((c) => c.default_policy_id === p.id).length;
            const usedBy = tokenUsed + oauthUsed;
            const enabledCount = Object.values(p.enabled_tools).filter(Boolean).length;
            const totalToolsCount = Object.keys(p.enabled_tools).length || TOTAL_TOOLS;
            const isSelected = p.id === activePolicy.id;
            const tone =
              p.level === 'full' || p.level === 'high'
                ? 'warning'
                : p.level === 'medium'
                  ? 'accent'
                  : 'neutral';
            return (
              <div
                key={p.id}
                className={
                  isSelected
                    ? `${styles.policyCard} ${styles.policyCardActive}`
                    : styles.policyCard
                }
                onClick={() => handleSelectPolicy(p.id)}
              >
                <div className="mb-row-between">
                  <span className="mb-section-title">{friendly}</span>
                  <Tooltip title="该方案已启用的内置工具数 / 全部内置工具总数（包含代码、运维、桌面及内置插件工具）">
                    <span>
                      <StatusChip tone={tone}>
                        已开 {enabledCount}/{totalToolsCount}
                      </StatusChip>
                    </span>
                  </Tooltip>
                </div>
                <div className="mb-text-xs mb-muted">{desc}</div>
                <div>
                  <Button
                    type="link"
                    size="small"
                    onClick={(e) => {
                      e.stopPropagation();
                      navigate('connections', { policy: p.id });
                    }}
                  >
                    已有 {usedBy} 个连接在用 →
                  </Button>
                </div>
              </div>
            );
          })}
        </div>
      </Section>

      <Section
        title={`「${getPolicyDisplayName(activePolicy.id, activePolicy.name)}」包含的能力`}
        description="展开分组可单独启停每项能力，并设置允许运行的命令与桌面操控策略。"
      >
        <PolicyToolGroupsSection
          overview={overview}
          activePolicy={activePolicy}
          expandedGroups={expandedGroups}
          onToggleExpand={(id) =>
            setExpandedGroups((prev) => ({ ...prev, [id]: !prev[id] }))
          }
          onUpdatePolicy={updateActivePolicy}
          onUpdateOverview={setOverview}
        />
      </Section>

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
              <div className={styles.fieldGrid2}>
                <div>
                  <div className={styles.fieldLabel}>单次最大输出 (Bytes)</div>
                  <InputNumber
                    min={1024}
                    max={524288}
                    step={4096}
                    className="mb-w-full"
                    value={overview.max_output_bytes}
                    onChange={(v) => setOverview({ ...overview, max_output_bytes: v || 32768 })}
                  />
                </div>
                <div>
                  <div className={styles.fieldLabel}>命令超时自动结束 (秒)</div>
                  <InputNumber
                    min={1}
                    max={300}
                    className="mb-w-full"
                    value={overview.shell_timeout_secs}
                    onChange={(v) => setOverview({ ...overview, shell_timeout_secs: v || 30 })}
                  />
                </div>
              </div>
            ),
          },
        ]}
      />

      <StickySaveBar
        open={isDirty}
        summary="当前权限方案有未保存的更改"
        saveText="保存方案"
        saving={saving}
        onSave={() => void handleSave()}
        onDiscard={handleDiscard}
      />
    </div>
  );
}
