import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Button,
  Card,
  Col,
  Collapse,
  Dropdown,
  Input,
  Popconfirm,
  Row,
  Select,
  Skeleton,
  Space,
  Tag,
  Tooltip,
  message,
} from 'antd';
import type { MenuProps } from 'antd';
import {
  CloseCircleOutlined,
  CompassOutlined,
  CopyOutlined,
  DeleteOutlined,
  GlobalOutlined,
  MoreOutlined,
  PlusOutlined,
  RedoOutlined,
  SearchOutlined,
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
import { ConfirmDanger, EmptyState, PageHeader, RelativeTime, StatusDot } from '../components/ui';
import { useNavigation } from '../utils/navigation';
import { getPolicyDisplayName } from '../utils/terminology';
import {
  ConnectionDetailDrawer,
  UnifiedConnection,
} from './tokens/ConnectionDetailDrawer';
import { ConnectAIModal } from './tokens/ConnectAIModal';
import { buildMcpConfigJson } from './tokens/exportHelpers';
import { LocalClientSyncCard } from '../components/LocalClientSyncCard';

export const TokensPage: React.FC = () => {
  const { params, navigate } = useNavigation();

  const [tokens, setTokens] = useState<TokenItem[]>([]);
  const [oauthClients, setOAuthClients] = useState<OAuthClientItem[]>([]);
  const [policies, setPolicies] = useState<PolicyProfile[]>([]);
  const [workspaces, setWorkspaces] = useState<WorkspaceItem[]>([]);
  const [audits, setAudits] = useState<AuditRecord[]>([]);
  const [loading, setLoading] = useState(true);

  const [selectedConn, setSelectedConn] = useState<UnifiedConnection | null>(null);
  const [connectModalOpen, setConnectModalOpen] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<UnifiedConnection | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [searchKw, setSearchKw] = useState('');
  const [kindFilter, setKindFilter] = useState<'' | 'token' | 'oauth'>('');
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

  const load = useCallback(async () => {
    setLoading(true);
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
      if (kindFilter && c.kind !== kindFilter) return false;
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

  const hasActiveFilters = Boolean(searchKw.trim()) || Boolean(kindFilter) || Boolean(policyFilter);

  const handleResetFilters = () => {
    setSearchKw('');
    setKindFilter('');
    setPolicyFilter('');
    if (params.policy) navigate('connections');
  };

  // Open detail drawer automatically if ?conn=name is in URL (supports both 'Name' and 'oauth:Name')
  useEffect(() => {
    if (!params.conn || allConnections.length === 0) return;
    const match = allConnections.find(
      (c) =>
        c.item.name === params.conn ||
        (c.kind === 'oauth' && `oauth:${c.item.name}` === params.conn)
    );
    if (match) setSelectedConn(match);
  }, [params.conn, allConnections]);

  // Keep selectedConn in sync with fresh data after reload
  useEffect(() => {
    if (!selectedConn) return;
    const updated = allConnections.find((c) =>
      c.kind === 'token' && selectedConn.kind === 'token'
        ? c.item.id === selectedConn.item.id
        : c.kind === 'oauth' && selectedConn.kind === 'oauth'
          ? c.item.client_id === selectedConn.item.client_id
          : false
    );
    if (updated) setSelectedConn(updated);
  }, [allConnections]);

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
      load();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleChangeWorkspaces = async (tokenId: string, allowedWorkspaces: string[]) => {
    try {
      await apiFetch(`/api/admin/tokens/${tokenId}/workspaces`, {
        method: 'PUT',
        body: JSON.stringify({ allowed_workspaces: allowedWorkspaces }),
      });
      message.success('已更新可访问的项目文件夹');
      load();
    } catch (e: any) {
      message.error(e.message);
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
      load();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleRestore = async (id: string) => {
    try {
      await apiFetch(`/api/admin/tokens/${id}/restore`, { method: 'POST' });
      message.success('已重新启用该连接');
      load();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleRevoke = async (id: string) => {
    try {
      await apiFetch(`/api/admin/tokens/${id}/revoke`, { method: 'POST' });
      load();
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
              style={{ padding: 0, height: 'auto' }}
              onClick={() => {
                message.destroy(key);
                handleRestore(id);
              }}
            >
              撤销
            </Button>
          </Space>
        ),
      });
    } catch (e: any) {
      message.error(e.message);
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
      load();
    } catch (e: any) {
      message.error(e.message);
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

    const menuItems: MenuProps['items'] = [
      {
        key: 'copy',
        icon: <CopyOutlined />,
        label: '复制配置',
        onClick: () => {
          if (conn.kind === 'oauth') {
            const text = `MCP 地址：${mcpUrl}\nClient ID：${conn.item.client_id}\nClient Secret：${conn.item.client_secret || ''}`;
            navigator.clipboard?.writeText(text);
          } else {
            const secret = conn.item.token || '<YOUR_KEY>';
            navigator.clipboard?.writeText(buildMcpConfigJson('cursor', mcpUrl, secret));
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
              onClick: () => handleRevoke(runtimeToken.id),
            },
          ]
        : []),
      { type: 'divider' as const },
      {
        key: 'delete',
        icon: <DeleteOutlined />,
        label: '删除连接',
        danger: true,
        onClick: () => {
          if (inactive) {
            handleDelete(conn);
          } else {
            setDeleteTarget(conn);
          }
        },
      },
    ];

    return (
      <Col xs={24} md={12} xl={8} key={cardKey}>
        <Card
          className="clickable-card"
          style={{ height: '100%', opacity: inactive ? 0.65 : 1 }}
          onClick={() => setSelectedConn(conn)}
        >
          <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
              <Space size={8}>
                {isOAuth ? (
                  <GlobalOutlined className="text-accent text-16" />
                ) : (
                  <ThunderboltOutlined className="text-accent text-16" />
                )}
                <span className="text-16 fw-600 text-primary">{name}</span>
              </Space>
              {isOAuth && <Tag color="geekblue">网页版</Tag>}
            </div>

            <div className="text-13 text-secondary">
              权限：<span className="text-primary fw-500">{getPolicyDisplayName(pid)}</span>
              {' · '}
              文件夹：
              <span className="text-primary">
                {wsList.length === 0 ? '全部文件夹' : wsList.slice(0, 2).join(', ') + (wsList.length > 2 ? ` +${wsList.length - 2}` : '')}
              </span>
            </div>

            <div className="text-12 text-secondary">
              最近使用：{usage.lastUsed ? <RelativeTime value={usage.lastUsed} /> : '尚未使用'}
              {' · '}
              今日 {usage.todayCount} 次
            </div>

            <div
              style={{
                display: 'flex',
                justifyContent: 'space-between',
                alignItems: 'center',
                paddingTop: 10,
                borderTop: '1px solid var(--border-secondary)',
              }}
              onClick={(e) => e.stopPropagation()}
            >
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
                <Space size={4}>
                  {runtimeToken && runtimeToken.revoked && (
                    <Button
                      size="small"
                      type="link"
                      icon={<RedoOutlined />}
                      onClick={() => handleRestore(runtimeToken.id)}
                    >
                      启用
                    </Button>
                  )}
                  <Popconfirm
                    title="删除后无法恢复，确认删除这条已停用的连接？"
                    okText="删除"
                    onConfirm={() => handleDelete(conn)}
                  >
                    <Button size="small" type="text" danger aria-label={`删除连接：${name}`} icon={<DeleteOutlined />} />
                  </Popconfirm>
                </Space>
              ) : (
                <Dropdown menu={{ items: menuItems }} trigger={['click']} placement="bottomRight">
                  <Tooltip title="更多操作">
                    <Button size="small" type="text" aria-label={`更多操作：${name}`} icon={<MoreOutlined />} />
                  </Tooltip>
                </Dropdown>
              )}
            </div>
          </div>
        </Card>
      </Col>
    );
  };

  return (
    <Space direction="vertical" size={16} style={{ width: '100%' }}>
      <PageHeader
        title="连接 AI"
        description={
          params.policy ? (
            <Space size={8}>
              <span>当前筛选权限方案：{getPolicyDisplayName(params.policy)}</span>
              <Button type="link" size="small" style={{ padding: 0 }} onClick={() => navigate('connections')}>
                查看全部
              </Button>
            </Space>
          ) : (
            '每个 AI 应用对应一个连接，点击卡片查看权限矩阵与接入配置。'
          )
        }
        extra={
          <Space size={8}>
            <Button icon={<CompassOutlined />} onClick={() => navigate('home', { wizard: '1' })}>
              使用向导
            </Button>
            <Button type="primary" icon={<PlusOutlined />} onClick={() => setConnectModalOpen(true)}>
              连接新的 AI
            </Button>
          </Space>
        }
      />

      {rawConnections.length > 0 && (
        <div className="filter-bar" style={{ marginBottom: 0 }}>
          <Space size={8} wrap style={{ flex: 1 }}>
            <Input
              allowClear
              prefix={<SearchOutlined style={{ color: 'var(--text-tertiary)' }} />}
              placeholder="搜索连接名称、文件夹或权限..."
              value={searchKw}
              onChange={(e) => setSearchKw(e.target.value)}
              style={{ width: 250, maxWidth: '100%', borderRadius: 9999 }}
            />
            <Select
              allowClear
              placeholder="全部连接方式"
              value={kindFilter || undefined}
              onChange={(v) => setKindFilter((v || '') as '' | 'token' | 'oauth')}
              style={{ width: 140 }}
              options={[
                { value: 'token', label: '本地 Token' },
                { value: 'oauth', label: '网页版 OAuth' },
              ]}
            />
            <Select
              allowClear
              placeholder="全部权限方案"
              value={policyFilter || undefined}
              onChange={(v) => {
                const next = v || '';
                setPolicyFilter(next);
                navigate('connections', next ? { policy: next } : undefined);
              }}
              style={{ width: 140 }}
              options={policies.map((p) => ({
                value: p.id,
                label: getPolicyDisplayName(p.id, p.name),
              }))}
            />
            {hasActiveFilters && (
              <Button
                type="text"
                size="small"
                icon={<CloseCircleOutlined />}
                onClick={handleResetFilters}
                style={{ color: 'var(--color-primary)' }}
              >
                重置筛选
              </Button>
            )}
          </Space>
          <span className="text-12 text-secondary">
            {hasActiveFilters
              ? `筛选命中 ${allConnections.length} 个（共 ${rawConnections.length} 个）`
              : `共 ${rawConnections.length} 个连接`}
          </span>
        </div>
      )}

      {loading && rawConnections.length === 0 ? (
        <Row gutter={[16, 16]}>
          {[1, 2, 3].map((k) => (
            <Col xs={24} md={12} xl={8} key={k}>
              <Card>
                <Skeleton active paragraph={{ rows: 3 }} />
              </Card>
            </Col>
          ))}
        </Row>
      ) : rawConnections.length === 0 ? (
        <Card>
          <EmptyState
            icon={<ThunderboltOutlined />}
            title="还没有 AI 连接进来"
            description="连接后，Claude Code、Cursor、Gemini 网页版等就能安全读取或修改你的项目。"
            action={
              <Button type="primary" icon={<PlusOutlined />} onClick={() => setConnectModalOpen(true)}>
                连接新的 AI
              </Button>
            }
          />
        </Card>
      ) : activeConns.length === 0 && inactiveConns.length === 0 ? (
        <Card>
          <EmptyState
            icon={<SearchOutlined />}
            title="当前筛选条件下没有匹配的连接"
            description="尝试清空搜索词或切换连接方式 / 权限方案。"
            action={<Button onClick={handleResetFilters}>重置筛选</Button>}
          />
        </Card>
      ) : (
        <>
          <Row gutter={[16, 16]}>{activeConns.map((c) => renderCard(c, false))}</Row>

          {inactiveConns.length > 0 && (
            <Collapse
              size="small"
              items={[
                {
                  key: 'inactive',
                  label: `已停用 / 已过期 (${inactiveConns.length})`,
                  children: (
                    <Row gutter={[16, 16]}>{inactiveConns.map((c) => renderCard(c, true))}</Row>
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
        onReload={load}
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
          await load();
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
        onConfirm={() => deleteTarget && handleDelete(deleteTarget)}
      />
    </Space>
  );
};
