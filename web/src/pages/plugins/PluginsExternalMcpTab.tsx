import { useCallback, useEffect, useMemo, useState } from 'react';
import { Modal, message } from 'antd';
import { PoliciesOverview, PolicyProfile, apiFetch } from '../../api';
import { EmptyState, ListSkeleton, StickySaveBar } from '../../components/ui';
import { getPolicyDisplayName } from '../../utils/terminology';
import { UpstreamMcpSection } from '../tools/UpstreamMcpSection';

export function PluginsExternalMcpTab() {
  const [overview, setOverview] = useState<PoliciesOverview | null>(null);
  const [originalSnapshot, setOriginalSnapshot] = useState('');
  const [activeId, setActiveId] = useState('medium');
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    setLoadError(null);
    try {
      const data = await apiFetch<PoliciesOverview>('/api/admin/policies');
      setOverview(data);
      setOriginalSnapshot(JSON.stringify(data));
      if (data.policies.length > 0 && !data.policies.some((p) => p.id === activeId)) {
        const preferred = data.policies.find((p) => p.id === 'medium') || data.policies[0];
        setActiveId(preferred.id);
      }
    } catch (e: unknown) {
      setLoadError(e instanceof Error ? e.message : '加载外部 MCP 策略失败');
    } finally {
      setLoading(false);
    }
  }, [activeId]);

  useEffect(() => {
    void load();
  }, [load]);

  const isDirty = useMemo(() => {
    if (!overview || !originalSnapshot) return false;
    return JSON.stringify(overview) !== originalSnapshot;
  }, [overview, originalSnapshot]);

  const activePolicy = overview?.policies.find((p) => p.id === activeId) || overview?.policies[0];

  const handleSelectPolicy = (nextId: string) => {
    if (nextId === activeId) return;
    if (isDirty) {
      Modal.confirm({
        title: '有尚未保存的放行规则',
        content: '切换权限方案前，是否先放弃当前未保存的放行规则更改？',
        okText: '放弃并切换',
        cancelText: '留下先保存',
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
      setOriginalSnapshot(JSON.stringify(overview));
      message.success(
        `已保存「${getPolicyDisplayName(activePolicy.id, activePolicy.name)}」方案的外部 MCP 放行规则`
      );
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存失败');
    } finally {
      setSaving(false);
    }
  };

  if (loadError) {
    return (
      <div className="mb-surface">
        <EmptyState
          error
          title="加载外部 MCP 配置失败"
          description={loadError}
          onRetry={() => void load()}
        />
      </div>
    );
  }

  if (loading && !overview) {
    return <ListSkeleton rows={4} />;
  }

  if (!overview || !activePolicy) return null;

  const activePolicyLabel = getPolicyDisplayName(activePolicy.id, activePolicy.name);

  return (
    <div>
      <UpstreamMcpSection
        policies={overview.policies}
        activePolicy={activePolicy}
        onSelectPolicy={handleSelectPolicy}
        onUpdatePolicy={updateActivePolicy}
      />
      <StickySaveBar
        open={isDirty}
        summary={`尚未保存：「${activePolicyLabel}」方案的外部 MCP 放行规则`}
        saveText="保存规则"
        saving={saving}
        onSave={() => void handleSave()}
        onDiscard={() => {
          if (originalSnapshot) {
            setOverview(JSON.parse(originalSnapshot) as PoliciesOverview);
          }
        }}
      />
    </div>
  );
}
