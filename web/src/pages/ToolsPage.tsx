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

const POLICY_SECTIONS = [
  { id: 'presets', label: '预设方案' },
  { id: 'capabilities', label: '能力与白名单' },
  { id: 'guards', label: '安全与审批' },
  { id: 'pins', label: '工具钉选' },
  { id: 'skills', label: 'Skills' },
  { id: 'upstream', label: '上游 MCP' },
  { id: 'limits', label: '高级限制' },
] as const;

type PolicySectionId = (typeof POLICY_SECTIONS)[number]['id'];

export function ToolsPage() {
  const { params, navigate } = useNavigation();

  const [overview, setOverview] = useState<PoliciesOverview | null>(null);
  const [originalSnapshot, setOriginalSnapshot] = useState<string>('');
  const [tokens, setTokens] = useState<TokenItem[]>([]);
  const [oauthClients, setOAuthClients] = useState<OAuthClientItem[]>([]);
  const [activeId, setActiveId] = useState<string>('low');
  const [activeSection, setActiveSection] = useState<PolicySectionId>('presets');
  const [expandedGroups, setExpandedGroups] = useState<Record<string, boolean>>({});
  const [limitsOpen, setLimitsOpen] = useState(false);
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

  useEffect(() => {
    if (!overview) return;
    const els = POLICY_SECTIONS.map((s) => document.getElementById(`policy-sec-${s.id}`)).filter(
      (el): el is HTMLElement => !!el
    );
    if (els.length === 0 || typeof IntersectionObserver === 'undefined') return;
    const obs = new IntersectionObserver(
      (entries) => {
        const visible = entries
          .filter((e) => e.isIntersecting)
          .sort((a, b) => a.boundingClientRect.top - b.boundingClientRect.top);
        if (visible.length > 0) {
          const id = visible[0].target.id.replace('policy-sec-', '') as PolicySectionId;
          setActiveSection(id);
        }
      },
      { rootMargin: '-72px 0px -65% 0px', threshold: 0 }
    );
    els.forEach((el) => obs.observe(el));
    return () => obs.disconnect();
  }, [overview]);

  const scrollToSection = (secId: PolicySectionId) => {
    setActiveSection(secId);
    if (secId === 'limits') {
      setLimitsOpen(true);
    }
    const el = document.getElementById(`policy-sec-${secId}`);
    el?.scrollIntoView({ behavior: 'smooth', block: 'start' });
  };

  const jumpToWhitelist = () => {
    setActiveSection('capabilities');
    setExpandedGroups((prev) => ({ ...prev, exec: true }));
    window.requestAnimationFrame(() => {
      const target =
        document.querySelector('[data-focus-id="policy-group-exec"]') ||
        document.getElementById('policy-sec-capabilities');
      target?.scrollIntoView({ behavior: 'smooth', block: 'start' });
    });
  };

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

      <nav className={styles.stickyNav} aria-label="权限方案页内导航">
        {POLICY_SECTIONS.map((sec) => (
          <button
            key={sec.id}
            type="button"
            className={
              activeSection === sec.id
                ? `${styles.navPill} ${styles.navPillActive}`
                : styles.navPill
            }
            onClick={() => scrollToSection(sec.id)}
          >
            {sec.label}
          </button>
        ))}
        <span className={styles.navDivider} />
        <button type="button" className={styles.navPillQuick} onClick={jumpToWhitelist}>
          直达：命令 / 应用 / 服务白名单
        </button>
      </nav>

      <div id="policy-sec-presets" className={styles.secAnchor}>
      <Section title="三档预设方案" description="点击任一方案在下方精细开关工具、命令与桌面边界。">
        <div className={styles.policyGrid}>
          {overview.policies.map((p) => {
            const friendly = getPolicyDisplayName(p.id, p.name);
            const desc = POLICY_FRIENDLY_DESC[p.id] || p.description;
            const tokenUsed = tokens.filter((t) => !t.revoked && t.policy_id === p.id).length;
            const oauthUsed = oauthClients.filter((c) => c.default_policy_id === p.id).length;
            const usedBy = tokenUsed + oauthUsed;
            const coreToolNames = TOOL_GROUPS.flatMap((g) => g.tools.map((t) => t.name));
            const enabledCount = coreToolNames.filter((name) => Boolean(p.enabled_tools[name])).length;
            const totalToolsCount = TOTAL_TOOLS;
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
      </div>

      <div id="policy-sec-capabilities" className={styles.secAnchor}>
      <Section
        title={`「${getPolicyDisplayName(activePolicy.id, activePolicy.name)}」包含的能力`}
        description="展开分组可单独启停核心 5 组高频能力并配置命令/应用/服务白名单（其余内置自动化与插件工具随方案同步启用）。"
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
      </div>

      <div id="policy-sec-guards" className={styles.secAnchor}>
        <SecurityGuardsSection />
      </div>

      <div id="policy-sec-pins" className={styles.secAnchor}>
        <ToolGroupsAndPinsSection />
      </div>

      <div id="policy-sec-skills" className={styles.secAnchor}>
        <SkillsSection />
      </div>

      <div id="policy-sec-upstream" className={styles.secAnchor}>
        <UpstreamMcpSection activePolicy={activePolicy} onUpdatePolicy={updateActivePolicy} />
      </div>

      <div id="policy-sec-limits" className={styles.secAnchor}>
      <Collapse
        size="small"
        activeKey={limitsOpen || overview.shell_timeout_secs !== 30 ? ['advanced'] : []}
        onChange={(keys) =>
          setLimitsOpen(Array.isArray(keys) ? keys.includes('advanced') : keys === 'advanced')
        }
        items={[
          {
            key: 'advanced',
            label: '高级限制（命令超时）',
            children: (
              <div className={styles.fieldGrid2}>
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
                <div className="mb-text-xs mb-muted">
                  单次工具响应字节上限已统一归口至上方「安全与审批 → 传输与输出预算防护」中配置。
                </div>
              </div>
            ),
          },
        ]}
      />
      </div>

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
