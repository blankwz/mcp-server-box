import { useCallback, useEffect, useMemo, useState } from 'react';
import { Button, Collapse, Popconfirm, Select, Space, message } from 'antd';
import {
  CopyOutlined,
  DeleteOutlined,
  GlobalOutlined,
  PlusOutlined,
  RedoOutlined,
  StopOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import {
  AuditRecord,
  OAuthClientItem,
  PoliciesOverview,
  PolicyProfile,
  TokenItem,
  WorkspaceItem,
  apiFetch,
} from '../api';
import { LocalClientSyncCard } from '../components/LocalClientSyncCard';
import {
  ActionMenu,
  ActionMenuItem,
  ConfirmDanger,
  EmptyState,
  FilterBar,
  ListSkeleton,
  PageHeader,
  RelativeTime,
  StatusChip,
  StatusDot,
} from '../components/ui';
import { useNavigation } from '../utils/navigation';
import { getPolicyDisplayName } from '../utils/terminology';
import { ConnectAIModal } from './tokens/ConnectAIModal';
import { ConnectionDetailDrawer, UnifiedConnection } from './tokens/ConnectionDetailDrawer';
import { buildMcpConfigJson } from './tokens/exportHelpers';
import styles from './tokens/tokens.module.css';

export function TokensPage() {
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
      setTokens(toks);
      setPolicies(polOverview.policies);
      setWorkspaces(wsList);
      setOAuthClients(oClients);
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

  const allConnections = useMemo<UnifiedConnection[]>(() => {
    const kw = searchKw.trim().toLowerCase();
    return rawConnections.filter((c) => {
      if (kindFilter !== 'all' && c.kind !== kindFilter) return false;
      const pid = c.kind === 'token' ? c.item.policy_id : c.item.default_policy_id;
      if (policyFilter && pid !== policyFilter) return false;
      if (!kw) return true;
      const wsText = (c.item.allowed_workspaces || []).join(' ').toLowerCase();
      return (
        c.item.name.toLowerCase().includes(kw) ||
        wsText.includes(kw) ||
        getPolicyDisplayName(pid).toLowerCase().includes(kw)
      );
    });
  }, [rawConnections, kindFilter, policyFilter, searchKw]);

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

  const isTokenExpired = (t: TokenItem) =>
    Boolean(t.expires_at && new Date(t.expires_at).getTime() < Date.now());

  const getPrimaryOAuthToken = (c: UnifiedConnection): TokenItem | null => {
    if (c.kind !== 'oauth' || !c.linkedTokens?.length) return null;
    return c.linkedTokens.find((t) => !t.revoked && !isTokenExpired(t)) || c.linkedTokens[0];
  };

  const isExpired = (c: UnifiedConnection) => {
    if (c.kind === 'token') return isTokenExpired(c.item);
    const linked = getPrimaryOAuthToken(c);
    return Boolean(linked && !linked.revoked && isTokenExpired(linked));
  };

  const isRevoked = (c: UnifiedConnection) => {
    if (c.kind === 'token') return c.item.revoked;
    const linked = getPrimaryOAuthToken(c);
    return Boolean(linked && linked.revoked);
  };

  const activeConns = allConnections.filter((c) => !isRevoked(c) && !isExpired(c));
  const inactiveConns = allConnections.filter((c) => isRevoked(c) || isExpired(c));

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
    patch: { default_policy_id?: string; allowed_workspaces?: string[] }
  ) => {
    try {
      await apiFetch(`/api/admin/oauth-clients/${encodeURIComponent(clientId)}`, {
        method: 'PUT',
        body: JSON.stringify(patch),
      });
      message.success('已同步更新网页版连接权限配置');
      await load(false);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '更新失败');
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
        content: (
          <Space size={8}>
            <span>已停用该连接</span>
            <Button
              type="link"
              size="small"
              onClick={() => {
                message.destroy(key);
                void handleRestore(id);
              }}
            >
              撤销
            </Button>
          </Space>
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

  const renderCard = (conn: UnifiedConnection, inactive = false) => {
    const isOAuth = conn.kind === 'oauth';
    const name = conn.item.name;
    const pid = isOAuth ? conn.item.default_policy_id : conn.item.policy_id;
    const wsList = conn.item.allowed_workspaces || [];
    const linkedToken = getPrimaryOAuthToken(conn);
    const directUsage = usageByConn[name];
    const oauthUsage = isOAuth ? usageByConn[`oauth:${name}`] : undefined;
    const usage = {
      todayCount: (directUsage?.todayCount || 0) + (oauthUsage?.todayCount || 0),
      lastUsed:
        directUsage?.lastUsed && oauthUsage?.lastUsed
          ? new Date(directUsage.lastUsed).getTime() >= new Date(oauthUsage.lastUsed).getTime()
            ? directUsage.lastUsed
            : oauthUsage.lastUsed
          : directUsage?.lastUsed || oauthUsage?.lastUsed,
    };
    const cardKey = isOAuth ? `oauth:${conn.item.client_id}` : `tok:${conn.item.id}`;
    const runtimeToken = conn.kind === 'token' ? conn.item : linkedToken;

    const menuItems: ActionMenuItem[] = [
      {
        key: 'copy',
        icon: <CopyOutlined />,
        label: '复制配置',
        onClick: () => {
          if (conn.kind === 'oauth') {
            const text = `MCP 地址：${mcpUrl}\nClient ID：${conn.item.client_id}\nClient Secret：${conn.item.client_secret || ''}`;
            void navigator.clipboard?.writeText(text);
          } else {
            const secret = conn.item.token || '<YOUR_KEY>';
            void navigator.clipboard?.writeText(buildMcpConfigJson('cursor', mcpUrl, secret));
          }
          message.success('已复制接入配置');
        },
      },
      ...(runtimeToken && !runtimeToken.revoked
        ? [
            {
              key: 'revoke',
              icon: <StopOutlined />,
              label: isOAuth ? '停用授权' : '停用连接',
              onClick: () => void handleRevoke(runtimeToken.id),
            },
          ]
        : []),
      {
        key: 'delete',
        icon: <DeleteOutlined />,
        label: '删除连接',
        danger: true,
        onClick: () => {
          if (inactive) {
            void handleDelete(conn);
          } else {
            setDeleteTarget(conn);
          }
        },
      },
    ];

    return (
      <div
        key={cardKey}
        className={inactive ? `${styles.connCard} ${styles.connCardInactive}` : styles.connCard}
        onClick={() => setSelectedConn(conn)}
      >
        <div className={styles.connHead}>
          <div className={styles.connTitleRow}>
            {isOAuth ? (
              <GlobalOutlined className={styles.connIcon} />
            ) : (
              <ThunderboltOutlined className={styles.connIcon} />
            )}
            <span className={styles.connName}>{name}</span>
          </div>
          {isOAuth && <StatusChip tone="accent">网页版</StatusChip>}
        </div>

        <div className={styles.connMeta}>
          权限：<span className="mb-text mb-fw-500">{getPolicyDisplayName(pid)}</span>
          {' · '}
          文件夹：
          <span className="mb-text">
            {wsList.length === 0
              ? '全部文件夹'
              : wsList.slice(0, 2).join(', ') + (wsList.length > 2 ? ` +${wsList.length - 2}` : '')}
          </span>
        </div>

        <div className="mb-text-xs mb-tertiary mb-tabular">
          最近使用：{usage.lastUsed ? <RelativeTime value={usage.lastUsed} /> : '尚未使用'}
          {' · '}
          今日 {usage.todayCount} 次
        </div>

        <div className={styles.connFoot} onClick={(e) => e.stopPropagation()}>
          <StatusDot
            status={inactive ? 'idle' : isOAuth && !linkedToken ? 'idle' : 'ok'}
            label={
              isRevoked(conn)
                ? isOAuth
                  ? '已停用授权'
                  : '已停用'
                : isExpired(conn)
                  ? '已过期'
                  : isOAuth
                    ? linkedToken
                      ? '已授权'
                      : '待授权'
                    : '正常'
            }
            muted
          />

          {inactive ? (
            <div className="mb-row">
              {runtimeToken && runtimeToken.revoked && (
                <Button
                  size="small"
                  type="link"
                  icon={<RedoOutlined />}
                  onClick={() => void handleRestore(runtimeToken.id)}
                >
                  启用
                </Button>
              )}
              <Popconfirm
                title="删除后无法恢复，确认删除这条已停用的连接？"
                okText="删除"
                cancelText="取消"
                okButtonProps={{ danger: true }}
                onConfirm={() => void handleDelete(conn)}
              >
                <Button
                  size="small"
                  type="text"
                  danger
                  aria-label={`删除连接：${name}`}
                  icon={<DeleteOutlined />}
                />
              </Popconfirm>
            </div>
          ) : (
            <ActionMenu items={menuItems} ariaLabel={`更多操作：${name}`} />
          )}
        </div>
      </div>
    );
  };

  const tokenCount = rawConnections.filter((c) => c.kind === 'token').length;
  const oauthCount = rawConnections.length - tokenCount;

  return (
    <div className="mb-stack-16">
      <PageHeader
        title="连接 AI"
        description={
          params.policy
            ? `当前筛选权限方案：${getPolicyDisplayName(params.policy)}`
            : '每个 AI 应用对应一个连接，点击卡片查看权限矩阵与接入配置。'
        }
        actions={
          <Button
            type="primary"
            icon={<PlusOutlined />}
            onClick={() => setConnectModalOpen(true)}
          >
            连接新的 AI
          </Button>
        }
      />

      {rawConnections.length > 0 && (
        <FilterBar
          searchValue={searchKw}
          searchPlaceholder="搜索连接名称、文件夹或权限…"
          onSearchChange={setSearchKw}
          chips={[
            { key: 'all', label: '全部', count: rawConnections.length },
            { key: 'token', label: '本地连接', count: tokenCount },
            { key: 'oauth', label: '网页版 OAuth', count: oauthCount },
          ]}
          activeChip={kindFilter}
          onChipChange={(k) => setKindFilter(k as 'all' | 'token' | 'oauth')}
          filters={
            <Select
              allowClear
              className={styles.filterSelect}
              placeholder="全部权限方案"
              value={policyFilter || undefined}
              onChange={(v) => {
                const next = v || '';
                setPolicyFilter(next);
                navigate('connections', next ? { policy: next } : undefined);
              }}
              options={policies.map((p) => ({
                value: p.id,
                label: getPolicyDisplayName(p.id, p.name),
              }))}
            />
          }
          hasActiveFilter={hasActiveFilters}
          onClear={handleResetFilters}
          resultCount={allConnections.length}
          resultUnit="个连接"
        />
      )}

      {loadError ? (
        <div className="mb-surface">
          <EmptyState
            error
            title="加载连接列表失败"
            description={loadError}
            onRetry={() => void load(true)}
          />
        </div>
      ) : loading && rawConnections.length === 0 ? (
        <ListSkeleton rows={3} />
      ) : rawConnections.length === 0 ? (
        <div className="mb-surface">
          <EmptyState
            icon={<ThunderboltOutlined />}
            title="还没有 AI 连接进来"
            description="连接后，Claude Code、Cursor、Gemini 网页版等就能安全读取或修改你的项目。"
            action={<Button onClick={() => setConnectModalOpen(true)}>连接新的 AI</Button>}
          />
        </div>
      ) : activeConns.length === 0 && inactiveConns.length === 0 ? (
        <div className="mb-surface">
          <EmptyState
            title="当前筛选条件下没有匹配的连接"
            description="尝试清空搜索词或切换连接方式与权限方案。"
            action={<Button onClick={handleResetFilters}>清空筛选</Button>}
          />
        </div>
      ) : (
        <>
          <div className={styles.connGrid}>{activeConns.map((c) => renderCard(c, false))}</div>

          {inactiveConns.length > 0 && (
            <Collapse
              size="small"
              items={[
                {
                  key: 'inactive',
                  label: `已停用 / 已过期 (${inactiveConns.length})`,
                  children: (
                    <div className={styles.connGrid}>
                      {inactiveConns.map((c) => renderCard(c, true))}
                    </div>
                  ),
                },
              ]}
            />
          )}
        </>
      )}

      <LocalClientSyncCard tokens={tokens} defaultEndpointUrl={mcpUrl} />

      <ConnectionDetailDrawer
        connection={selectedConn}
        policies={policies}
        workspaces={workspaces}
        audits={audits}
        mcpUrl={mcpUrl}
        onClose={() => {
          setSelectedConn(null);
          if (params.conn) navigate('connections');
        }}
        onChangePolicy={handleChangePolicy}
        onChangeWorkspaces={handleChangeWorkspaces}
        onChangeOAuthConfig={handleChangeOAuthConfig}
        onRevokeToken={handleRevoke}
        onRestoreToken={handleRestore}
        onReload={() => void load(false)}
      />

      <ConnectAIModal
        open={connectModalOpen}
        policies={policies}
        workspaces={workspaces}
        onCancel={() => {
          setConnectModalOpen(false);
          if (params.action) navigate('connections');
        }}
        onCreated={async (createdName) => {
          await load(false);
          navigate('connections', { conn: createdName, focus: 'connection-setup-section' });
        }}
      />

      <ConfirmDanger
        open={!!deleteTarget}
        title={`删除连接「${deleteTarget?.item.name || ''}」`}
        description="删除后，使用该连接的 AI 将立即无法访问你的项目文件夹。"
        confirmWord={deleteTarget?.item.name || ''}
        okText="确认删除"
        loading={deleting}
        onCancel={() => setDeleteTarget(null)}
        onConfirm={() => deleteTarget && void handleDelete(deleteTarget)}
      />
    </div>
  );
}
