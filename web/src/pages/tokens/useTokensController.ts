import { createElement, useCallback, useDeferredValue, useEffect, useMemo, useState } from 'react';
import { Button, Space, message } from 'antd';
import {
  AuditRecord,
  OAuthClientItem,
  PoliciesOverview,
  PolicyProfile,
  TokenItem,
  WorkspaceItem,
  apiFetch,
} from '../../api';
import { useNavigation } from '../../utils/navigation';
import { getPolicyDisplayName } from '../../utils/terminology';
import type { UnifiedConnection } from './ConnectionDetailDrawer';

export function isTokenExpired(t: TokenItem): boolean {
  return Boolean(t.expires_at && new Date(t.expires_at).getTime() < Date.now());
}

export function getPrimaryOAuthToken(c: UnifiedConnection): TokenItem | null {
  if (c.kind !== 'oauth' || !c.linkedTokens?.length) return null;
  return c.linkedTokens.find((t) => !t.revoked && !isTokenExpired(t)) || c.linkedTokens[0];
}

export function isConnectionExpired(c: UnifiedConnection): boolean {
  if (c.kind === 'token') return isTokenExpired(c.item);
  const linked = getPrimaryOAuthToken(c);
  return Boolean(linked && !linked.revoked && isTokenExpired(linked));
}

export function isConnectionRevoked(c: UnifiedConnection): boolean {
  if (c.kind === 'token') return c.item.revoked;
  const linked = getPrimaryOAuthToken(c);
  return Boolean(linked && linked.revoked);
}

export function useTokensController() {
  const { params, navigate } = useNavigation();

  const [tokens, setTokens] = useState<TokenItem[]>([]);
  const [oauthClients, setOAuthClients] = useState<OAuthClientItem[]>([]);
  const [policies, setPolicies] = useState<PolicyProfile[]>([]);
  const [workspaces, setWorkspaces] = useState<WorkspaceItem[]>([]);
  const [audits, setAudits] = useState<AuditRecord[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);

  const [selectedConn, setSelectedConn] = useState<UnifiedConnection | null>(null);
  const [connectModalOpen, setConnectModalOpen] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<UnifiedConnection | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [searchKw, setSearchKw] = useState('');
  const [kindFilter, setKindFilter] = useState<'all' | 'token' | 'oauth'>('all');
  const [policyFilter, setPolicyFilter] = useState<string>(params.policy || '');

  useEffect(() => {
    if (params.policy !== undefined) {
      setPolicyFilter(params.policy || '');
    }
  }, [params.policy]);

  const origin =
    window.location.origin && window.location.origin !== 'null'
      ? window.location.origin
      : 'http://127.0.0.1:8787';
  const mcpUrl = `${origin}/mcp`;

  const load = useCallback(async (isInitial = false) => {
    if (isInitial) setLoading(true);
    setLoadError(null);
    try {
      const [toks, polOverview, wsList, oClients, auditList] = await Promise.all([
        apiFetch<TokenItem[]>('/api/admin/tokens'),
        apiFetch<PoliciesOverview>('/api/admin/policies'),
        apiFetch<WorkspaceItem[]>('/api/admin/workspaces'),
        apiFetch<OAuthClientItem[]>('/api/admin/oauth-clients'),
        apiFetch<AuditRecord[]>('/api/admin/audits?limit=200').catch(() => [] as AuditRecord[]),
      ]);
      setTokens(Array.isArray(toks) ? toks : []);
      setPolicies(Array.isArray(polOverview?.policies) ? polOverview.policies : []);
      setWorkspaces(Array.isArray(wsList) ? wsList : []);
      setOAuthClients(Array.isArray(oClients) ? oClients : []);
      setAudits(auditList);
    } catch (e: unknown) {
      setLoadError(e instanceof Error ? e.message : '加载连接列表失败');
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load(true);
  }, [load]);

  useEffect(() => {
    if (params.action === 'new') {
      setConnectModalOpen(true);
    }
  }, [params.action]);

  const rawConnections = useMemo<UnifiedConnection[]>(() => {
    const oauthLinkedNames = new Set(oauthClients.map((c) => `oauth:${c.name}`));
    const standaloneTokens = tokens
      .filter((t) => !oauthLinkedNames.has(t.name))
      .map((item) => ({ kind: 'token' as const, item }));
    const mergedOAuth = oauthClients.map((item) => ({
      kind: 'oauth' as const,
      item,
      linkedTokens: tokens.filter((t) => t.name === `oauth:${item.name}`),
    }));
    return [...mergedOAuth, ...standaloneTokens];
  }, [tokens, oauthClients]);

  const deferredSearchKw = useDeferredValue(searchKw);

  const allConnections = useMemo<UnifiedConnection[]>(() => {
    const kw = deferredSearchKw.trim().toLowerCase();
    return rawConnections.filter((c) => {
      if (kindFilter !== 'all' && c.kind !== kindFilter) return false;
      const pid = c.kind === 'token' ? c.item.policy_id : c.item.default_policy_id;
      if (policyFilter && pid !== policyFilter) return false;
      if (!kw) return true;
      const wsText = (c.item.allowed_workspaces || []).join(' ').toLowerCase();
      return (
        c.item.name.toLowerCase().includes(kw) ||
        (c.kind === 'oauth' && `oauth:${c.item.name}`.toLowerCase().includes(kw)) ||
        (c.item.app_name || '').toLowerCase().includes(kw) ||
        (c.item.account || '').toLowerCase().includes(kw) ||
        wsText.includes(kw) ||
        getPolicyDisplayName(pid).toLowerCase().includes(kw)
      );
    });
  }, [rawConnections, kindFilter, policyFilter, deferredSearchKw]);

  const hasActiveFilters =
    Boolean(searchKw.trim()) || kindFilter !== 'all' || Boolean(policyFilter);

  const handleResetFilters = () => {
    setSearchKw('');
    setKindFilter('all');
    setPolicyFilter('');
    if (params.policy) navigate('connections');
  };

  useEffect(() => {
    if (!params.conn || rawConnections.length === 0) return;
    const match = rawConnections.find(
      (c) =>
        c.item.name === params.conn ||
        (c.kind === 'oauth' && `oauth:${c.item.name}` === params.conn)
    );
    if (match) setSelectedConn(match);
  }, [params.conn, rawConnections]);

  useEffect(() => {
    if (!selectedConn) return;
    const updated = rawConnections.find((c) =>
      c.kind === 'token' && selectedConn.kind === 'token'
        ? c.item.id === selectedConn.item.id
        : c.kind === 'oauth' && selectedConn.kind === 'oauth'
          ? c.item.client_id === selectedConn.item.client_id
          : false
    );
    if (updated) setSelectedConn(updated);
  }, [rawConnections, selectedConn]);

  const usageByConn = useMemo(() => {
    const startOfToday = new Date();
    startOfToday.setHours(0, 0, 0, 0);
    const todayMs = startOfToday.getTime();
    const map: Record<string, { todayCount: number; lastUsed?: string }> = {};
    for (const a of audits) {
      const name = a.token_name;
      if (!name) continue;
      if (!map[name]) map[name] = { todayCount: 0, lastUsed: a.timestamp };
      const ts = new Date(a.timestamp).getTime();
      if (!Number.isNaN(ts) && ts >= todayMs) {
        map[name].todayCount += 1;
      }
    }
    return map;
  }, [audits]);

  const activeConns = useMemo(
    () => allConnections.filter((c) => !isConnectionRevoked(c) && !isConnectionExpired(c)),
    [allConnections]
  );
  const inactiveConns = useMemo(
    () => allConnections.filter((c) => isConnectionRevoked(c) || isConnectionExpired(c)),
    [allConnections]
  );

  const handleChangePolicy = async (tokenId: string, policyId: string) => {
    try {
      await apiFetch(`/api/admin/tokens/${tokenId}/policy`, {
        method: 'PUT',
        body: JSON.stringify({ policy_id: policyId }),
      });
      message.success('已更新权限方案');
      await load(false);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '更新失败');
    }
  };

  const handleChangeWorkspaces = async (tokenId: string, allowedWorkspaces: string[]) => {
    try {
      await apiFetch(`/api/admin/tokens/${tokenId}/workspaces`, {
        method: 'PUT',
        body: JSON.stringify({ allowed_workspaces: allowedWorkspaces }),
      });
      message.success('已更新可访问的项目文件夹');
      await load(false);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '更新失败');
    }
  };

  const handleChangeOAuthConfig = async (
    clientId: string,
    patch: {
      name?: string;
      app_name?: string;
      account?: string;
      default_policy_id?: string;
      allowed_workspaces?: string[];
      redirect_uris?: string[];
      auto_approve?: boolean;
    }
  ) => {
    try {
      await apiFetch(`/api/admin/oauth-clients/${encodeURIComponent(clientId)}`, {
        method: 'PUT',
        body: JSON.stringify(patch),
      });
      message.success('已同步更新网页版连接配置');
      await load(false);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '更新失败');
    }
  };

  const handleUpdateTokenMeta = async (
    tokenId: string,
    patch: { name?: string; app_name?: string; account?: string; ip_whitelist?: string[] }
  ) => {
    try {
      await apiFetch(`/api/admin/tokens/${encodeURIComponent(tokenId)}`, {
        method: 'PUT',
        body: JSON.stringify(patch),
      });
      message.success('已保存连接信息');
      await load(false);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存失败');
    }
  };

  const handleRestore = async (id: string) => {
    try {
      await apiFetch(`/api/admin/tokens/${id}/restore`, { method: 'POST' });
      message.success('已重新启用该连接');
      await load(false);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '启用失败');
    }
  };

  const handleRevoke = async (id: string) => {
    try {
      await apiFetch(`/api/admin/tokens/${id}/revoke`, { method: 'POST' });
      await load(false);
      const key = `revoke_${id}`;
      message.success({
        key,
        duration: 5,
        content: createElement(
          Space,
          { size: 8 },
          createElement('span', null, '已停用该连接'),
          createElement(
            Button,
            {
              type: 'link',
              size: 'small',
              onClick: () => {
                message.destroy(key);
                void handleRestore(id);
              },
            },
            '撤销'
          )
        ),
      });
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '停用失败');
    }
  };

  const handleDelete = async (conn: UnifiedConnection) => {
    setDeleting(true);
    try {
      if (conn.kind === 'token') {
        await apiFetch(`/api/admin/tokens/${conn.item.id}`, { method: 'DELETE' });
      } else {
        await apiFetch(`/api/admin/oauth-clients/${encodeURIComponent(conn.item.client_id)}`, {
          method: 'DELETE',
        });
      }
      message.success(`已删除连接「${conn.item.name}」`);
      if (selectedConn?.item.name === conn.item.name) {
        setSelectedConn(null);
      }
      setDeleteTarget(null);
      await load(false);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '删除失败');
    } finally {
      setDeleting(false);
    }
  };

  return {
    params,
    navigate,
    tokens,
    policies,
    workspaces,
    audits,
    loading,
    loadError,
    selectedConn,
    setSelectedConn,
    connectModalOpen,
    setConnectModalOpen,
    deleteTarget,
    setDeleteTarget,
    deleting,
    searchKw,
    setSearchKw,
    kindFilter,
    setKindFilter,
    policyFilter,
    setPolicyFilter,
    mcpUrl,
    rawConnections,
    allConnections,
    activeConns,
    inactiveConns,
    usageByConn,
    hasActiveFilters,
    load,
    handleResetFilters,
    handleChangePolicy,
    handleChangeWorkspaces,
    handleChangeOAuthConfig,
    handleUpdateTokenMeta,
    handleRestore,
    handleRevoke,
    handleDelete,
  };
}
