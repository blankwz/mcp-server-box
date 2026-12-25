import { Button, Collapse, Popconfirm, Select, message } from 'antd';
import {
  CopyOutlined,
  DeleteOutlined,
  GlobalOutlined,
  PlusOutlined,
  RedoOutlined,
  StopOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import { LocalClientSyncCard } from '../components/LocalClientSyncCard';
import { NodesCard } from '../components/NodesCard';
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
import { getPolicyDisplayName } from '../utils/terminology';
import { hasActiveTextSelection } from '../utils/magpieUx';
import { useListKeyboardNav } from '../utils/useListKeyboardNav';
import { copyTextToClipboard } from '../utils/clipboard';
import { ConnectAIModal } from './tokens/ConnectAIModal';
import { ConnectionDetailDrawer, UnifiedConnection } from './tokens/ConnectionDetailDrawer';
import { buildMcpConfigJson } from './tokens/exportHelpers';
import {
  getPrimaryOAuthToken,
  isConnectionExpired,
  isConnectionRevoked,
  useTokensController,
} from './tokens/useTokensController';
import styles from './tokens/tokens.module.css';

export function TokensPage() {
  const ctrl = useTokensController();
  const kbdNav = useListKeyboardNav({
    items: ctrl.activeConns,
    enabled: !ctrl.selectedConn && !ctrl.connectModalOpen && !ctrl.deleteTarget,
    onOpen: (conn) => ctrl.setSelectedConn(conn),
  });

  const renderCard = (conn: UnifiedConnection, inactive = false, activeHighlight = false) => {
    const isOAuth = conn.kind === 'oauth';
    const name = conn.item.name;
    const pid = isOAuth ? conn.item.default_policy_id : conn.item.policy_id;
    const wsList = conn.item.allowed_workspaces || [];
    const linkedToken = getPrimaryOAuthToken(conn);
    const directUsage = ctrl.usageByConn[name];
    const oauthUsage = isOAuth ? ctrl.usageByConn[`oauth:${name}`] : undefined;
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
        onClick: async () => {
          const text =
            conn.kind === 'oauth'
              ? `MCP 地址：${ctrl.mcpUrl}\nClient ID：${conn.item.client_id}\nClient Secret：${conn.item.client_secret || ''}`
              : buildMcpConfigJson('cursor', ctrl.mcpUrl, conn.item.token || '<YOUR_KEY>');
          const ok = await copyTextToClipboard(text);
          if (ok) {
            message.success('已复制接入配置');
          } else {
            message.error('复制失败，请手动选中复制');
          }
        },
      },
      ...(runtimeToken && !runtimeToken.revoked
        ? [
            {
              key: 'revoke',
              icon: <StopOutlined />,
              label: isOAuth ? '停用授权' : '停用连接',
              onClick: () => void ctrl.handleRevoke(runtimeToken.id),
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
            void ctrl.handleDelete(conn);
          } else {
            ctrl.setDeleteTarget(conn);
          }
        },
      },
    ];

    const cls = [
      styles.connCard,
      inactive ? styles.connCardInactive : '',
      activeHighlight ? 'mb-kbd-active' : '',
    ]
      .filter(Boolean)
      .join(' ');

    return (
      <div
        key={cardKey}
        className={cls}
        onClick={() => {
          if (hasActiveTextSelection()) return;
          ctrl.setSelectedConn(conn);
        }}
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
          <div className="mb-row">
            {conn.item.app_name && <StatusChip tone="neutral">{conn.item.app_name}</StatusChip>}
            {isOAuth && <StatusChip tone="accent">网页版</StatusChip>}
          </div>
        </div>

        {conn.item.account && (
          <div className="mb-text-xs mb-muted">
            账号：<span className="mb-text">{conn.item.account}</span>
          </div>
        )}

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
              isConnectionRevoked(conn)
                ? isOAuth
                  ? '已停用授权'
                  : '已停用'
                : isConnectionExpired(conn)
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
                  onClick={() => void ctrl.handleRestore(runtimeToken.id)}
                >
                  启用
                </Button>
              )}
              <Popconfirm
                title="删除后无法恢复，确认删除这条已停用的连接？"
                okText="删除"
                cancelText="取消"
                okButtonProps={{ danger: true }}
                onConfirm={() => void ctrl.handleDelete(conn)}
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

  const tokenCount = ctrl.rawConnections.filter((c) => c.kind === 'token').length;
  const oauthCount = ctrl.rawConnections.length - tokenCount;

  return (
    <div className="mb-stack-16">
      <PageHeader
        title="连接 AI"
        description={
          ctrl.params.policy
            ? `当前筛选权限方案：${getPolicyDisplayName(ctrl.params.policy)}`
            : '每个 AI 应用对应一个连接，点击卡片查看权限矩阵与接入配置。'
        }
        actions={
          <Button
            type="primary"
            icon={<PlusOutlined />}
            onClick={() => ctrl.setConnectModalOpen(true)}
          >
            连接新的 AI
          </Button>
        }
      />

      {ctrl.rawConnections.length > 0 && (
        <FilterBar
          searchValue={ctrl.searchKw}
          searchPlaceholder="搜索连接名称、文件夹或权限…"
          onSearchChange={ctrl.setSearchKw}
          chips={[
            { key: 'all', label: '全部', count: ctrl.rawConnections.length },
            { key: 'token', label: '本地连接', count: tokenCount },
            { key: 'oauth', label: '网页版 OAuth', count: oauthCount },
          ]}
          activeChip={ctrl.kindFilter}
          onChipChange={(k) => ctrl.setKindFilter(k as 'all' | 'token' | 'oauth')}
          filters={
            <Select
              allowClear
              popupMatchSelectWidth={false}
              optionFilterProp="label"
              className={styles.filterSelect}
              placeholder="全部权限方案"
              value={ctrl.policyFilter || undefined}
              onChange={(v) => {
                const next = v || '';
                ctrl.setPolicyFilter(next);
                ctrl.navigate('connections', next ? { policy: next } : undefined);
              }}
              options={ctrl.policies.map((p) => ({
                value: p.id,
                label: getPolicyDisplayName(p.id, p.name),
              }))}
            />
          }
          hasActiveFilter={ctrl.hasActiveFilters}
          onClear={ctrl.handleResetFilters}
          resultCount={ctrl.allConnections.length}
          resultUnit="个连接"
        />
      )}

      {ctrl.loadError ? (
        <div className="mb-surface">
          <EmptyState
            error
            title="加载连接列表失败"
            description={ctrl.loadError}
            onRetry={() => void ctrl.load(true)}
          />
        </div>
      ) : ctrl.loading && ctrl.rawConnections.length === 0 ? (
        <ListSkeleton rows={3} />
      ) : ctrl.rawConnections.length === 0 ? (
        <div className="mb-surface">
          <EmptyState
            icon={<ThunderboltOutlined />}
            title="还没有 AI 连接进来"
            description="连接后，Claude Code、Cursor、Gemini 网页版等就能安全读取或修改你的项目。"
            action={<Button onClick={() => ctrl.setConnectModalOpen(true)}>连接新的 AI</Button>}
          />
        </div>
      ) : ctrl.activeConns.length === 0 && ctrl.inactiveConns.length === 0 ? (
        <div className="mb-surface">
          <EmptyState
            title="当前筛选条件下没有匹配的连接"
            description="尝试清空搜索词或切换连接方式与权限方案。"
            action={<Button onClick={ctrl.handleResetFilters}>清空筛选</Button>}
          />
        </div>
      ) : (
        <>
          <div className={styles.connGrid}>
            {ctrl.activeConns.map((c, idx) => renderCard(c, false, idx === kbdNav.activeIndex))}
          </div>

          {ctrl.inactiveConns.length > 0 && (
            <Collapse
              size="small"
              items={[
                {
                  key: 'inactive',
                  label: `已停用 / 已过期 (${ctrl.inactiveConns.length})`,
                  children: (
                    <div className={styles.connGrid}>
                      {ctrl.inactiveConns.map((c) => renderCard(c, true, false))}
                    </div>
                  ),
                },
              ]}
            />
          )}
        </>
      )}

      <LocalClientSyncCard tokens={ctrl.tokens} defaultEndpointUrl={ctrl.mcpUrl} />

      <NodesCard hubBaseUrl={ctrl.mcpUrl} />

      <ConnectionDetailDrawer
        connection={ctrl.selectedConn}
        policies={ctrl.policies}
        workspaces={ctrl.workspaces}
        audits={ctrl.audits}
        mcpUrl={ctrl.mcpUrl}
        onClose={() => {
          ctrl.setSelectedConn(null);
          if (ctrl.params.conn) ctrl.navigate('connections');
        }}
        onChangePolicy={ctrl.handleChangePolicy}
        onChangeWorkspaces={ctrl.handleChangeWorkspaces}
        onChangeOAuthConfig={ctrl.handleChangeOAuthConfig}
        onUpdateTokenMeta={ctrl.handleUpdateTokenMeta}
        onRevokeToken={ctrl.handleRevoke}
        onRestoreToken={ctrl.handleRestore}
        onReload={() => void ctrl.load(false)}
      />

      <ConnectAIModal
        open={ctrl.connectModalOpen}
        policies={ctrl.policies}
        workspaces={ctrl.workspaces}
        onCancel={() => {
          ctrl.setConnectModalOpen(false);
          if (ctrl.params.action) ctrl.navigate('connections');
        }}
        onCreated={async (createdName) => {
          await ctrl.load(false);
          ctrl.navigate('connections', { conn: createdName, focus: 'connection-setup-section' });
        }}
      />

      <ConfirmDanger
        open={!!ctrl.deleteTarget}
        title={`删除连接「${ctrl.deleteTarget?.item.name || ''}」`}
        description="删除后，使用该连接的 AI 将立即无法访问你的项目文件夹。"
        confirmWord={ctrl.deleteTarget?.item.name || ''}
        okText="确认删除"
        loading={ctrl.deleting}
        onCancel={() => ctrl.setDeleteTarget(null)}
        onConfirm={() => ctrl.deleteTarget && void ctrl.handleDelete(ctrl.deleteTarget)}
      />
    </div>
  );
}
