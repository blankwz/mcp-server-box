import { useEffect, useMemo, useState } from 'react';
import { Button, Segmented, message } from 'antd';
import {
  CopyOutlined,
  GlobalOutlined,
  RedoOutlined,
  StopOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import {
  AuditRecord,
  OAuthClientItem,
  PolicyProfile,
  TokenItem,
  WorkspaceItem,
} from '../../api';
import { ActionMenuItem, DetailDrawer, StatusChip } from '../../components/ui';
import { copyTextToClipboard } from '../../utils/clipboard';
import { useNavigation } from '../../utils/navigation';
import { AccessSection } from './AccessSection';
import { AdvancedSection } from './AdvancedSection';
import { RecentActivitySection } from './RecentActivitySection';
import { SetupSection } from './SetupSection';
import { buildMcpConfigJson } from './exportHelpers';
import styles from './tokens.module.css';

export type UnifiedConnection =
  | { kind: 'token'; item: TokenItem }
  | { kind: 'oauth'; item: OAuthClientItem; linkedTokens?: TokenItem[] };

type DrawerTab = 'access' | 'setup' | 'more';

export interface ConnectionDetailDrawerProps {
  connection: UnifiedConnection | null;
  policies: PolicyProfile[];
  workspaces: WorkspaceItem[];
  audits: AuditRecord[];
  mcpUrl: string;
  onClose: () => void;
  onChangePolicy: (tokenId: string, policyId: string) => Promise<void>;
  onChangeWorkspaces: (tokenId: string, allowedWorkspaces: string[]) => Promise<void>;
  onChangeOAuthConfig?: (
    clientId: string,
    patch: {
      name?: string;
      app_name?: string;
      account?: string;
      default_policy_id?: string;
      allowed_workspaces?: string[];
      redirect_uris?: string[];
    }
  ) => Promise<void>;
  onUpdateTokenMeta?: (
    tokenId: string,
    patch: { name?: string; app_name?: string; account?: string; ip_whitelist?: string[] }
  ) => Promise<void>;
  onRevokeToken?: (tokenId: string) => Promise<void>;
  onRestoreToken?: (tokenId: string) => Promise<void>;
  onReload: () => void;
}

export function ConnectionDetailDrawer({
  connection,
  policies,
  workspaces,
  audits,
  mcpUrl,
  onClose,
  onChangePolicy,
  onChangeWorkspaces,
  onChangeOAuthConfig,
  onUpdateTokenMeta,
  onRevokeToken,
  onRestoreToken,
  onReload,
}: ConnectionDetailDrawerProps) {
  const { params } = useNavigation();
  const [activeTab, setActiveTab] = useState<DrawerTab>('access');

  const connIdKey = connection
    ? connection.kind === 'token'
      ? `tok:${connection.item.id}`
      : `oauth:${connection.item.client_id}`
    : '';

  useEffect(() => {
    if (!connection) return;
    if (params.focus === 'connection-setup-section') {
      setActiveTab('setup');
    } else {
      setActiveTab('access');
    }
  }, [connIdKey, params.focus, connection]);

  const isOAuth = connection?.kind === 'oauth';
  const linkedTokens = connection?.kind === 'oauth' ? connection.linkedTokens || [] : [];
  const primaryLinkedToken = useMemo(() => {
    if (!isOAuth || linkedTokens.length === 0) return null;
    return linkedTokens.find((t) => !t.revoked) || linkedTokens[0];
  }, [isOAuth, linkedTokens]);

  const activeRuntimeToken: TokenItem | null =
    connection?.kind === 'token' ? connection.item : primaryLinkedToken;

  const connName = connection ? connection.item.name : '';
  const policyId = connection
    ? connection.kind === 'token'
      ? connection.item.policy_id
      : connection.item.default_policy_id
    : 'low';
  const allowedWs = connection ? connection.item.allowed_workspaces || [] : [];
  const isDisabled =
    connection?.kind === 'token'
      ? connection.item.revoked
      : Boolean(primaryLinkedToken && primaryLinkedToken.revoked);

  const accessibleFolders = useMemo(() => {
    if (allowedWs.length === 0) return workspaces;
    return workspaces.filter((w) => allowedWs.includes(w.name));
  }, [workspaces, allowedWs]);

  const currentPolicy = useMemo(
    () => policies.find((p) => p.id === policyId),
    [policies, policyId]
  );

  const recentRecords = useMemo(() => {
    const matchNames = isOAuth ? new Set([connName, `oauth:${connName}`]) : new Set([connName]);
    return audits.filter((a) => matchNames.has(a.token_name)).slice(0, 10);
  }, [audits, connName, isOAuth]);

  const secretText =
    connection?.kind === 'token'
      ? connection.item.token || '<YOUR_KEY>'
      : connection?.item.client_secret || '<YOUR_CLIENT_SECRET>';

  const handleQuickCopy = async () => {
    if (!connection) return;
    const text =
      connection.kind === 'oauth'
        ? `MCP 地址：${mcpUrl}`
        : buildMcpConfigJson('cursor', mcpUrl, secretText);
    const ok = await copyTextToClipboard(text);
    if (ok) {
      message.success(connection.kind === 'oauth' ? '已复制 MCP 地址' : '已复制接入配置');
    } else {
      message.error('复制失败，请手动复制');
    }
  };

  const drawerActions = useMemo<ActionMenuItem[] | undefined>(() => {
    if (!activeRuntimeToken) return undefined;
    if (isDisabled && onRestoreToken) {
      return [
        {
          key: 'restore',
          label: '重新启用此连接',
          icon: <RedoOutlined />,
          onClick: () => void onRestoreToken(activeRuntimeToken.id),
        },
      ];
    }
    if (!isDisabled && onRevokeToken) {
      return [
        {
          key: 'revoke',
          label: isOAuth ? '停用授权' : '停用此连接',
          icon: <StopOutlined />,
          danger: true,
          onClick: () => void onRevokeToken(activeRuntimeToken.id),
        },
      ];
    }
    return undefined;
  }, [activeRuntimeToken, isDisabled, isOAuth, onRestoreToken, onRevokeToken]);

  return (
    <DetailDrawer
      open={!!connection}
      onClose={onClose}
      size="lg"
      title={connName || '连接详情'}
      statusChip={
        connection ? (
          <StatusChip tone={isDisabled ? 'neutral' : 'success'} dot>
            {isDisabled ? '已停用' : '正常'}
          </StatusChip>
        ) : undefined
      }
      headerExtra={
        activeRuntimeToken && isDisabled && onRestoreToken ? (
          <Button
            size="small"
            icon={<RedoOutlined />}
            onClick={() => void onRestoreToken(activeRuntimeToken.id)}
          >
            重新启用
          </Button>
        ) : undefined
      }
      actions={drawerActions}
    >
      {connection && (
        <div className="mb-stack-20">
          {/* iOS App Identity Hero */}
          <div className={styles.iosHeroCard}>
            <div className={styles.iosHeroLeft}>
              <span
                className={`${styles.iosHeroIcon} ${
                  isOAuth ? styles.iosAppIconOAuth : styles.iosAppIconLocal
                }`}
              >
                {isOAuth ? <GlobalOutlined /> : <ThunderboltOutlined />}
              </span>
              <div className={styles.iosRowMain}>
                <div className={styles.iosRowTitleLine}>
                  <span className={styles.iosRowTitle}>{connName}</span>
                  {connection.item.app_name && (
                    <StatusChip tone="neutral">{connection.item.app_name}</StatusChip>
                  )}
                  <StatusChip tone={isOAuth ? 'accent' : 'neutral'}>
                    {isOAuth ? '网页版 OAuth' : '本地连接'}
                  </StatusChip>
                </div>
                <div className={styles.iosRowSub}>
                  {connection.item.account
                    ? `账号：${connection.item.account}`
                    : isOAuth
                      ? '通过浏览器 OAuth 回调授权连接'
                      : '通过 Bearer Key 连接本机 MCP 服务'}
                </div>
              </div>
            </div>
            <Button size="small" icon={<CopyOutlined />} onClick={() => void handleQuickCopy()}>
              {isOAuth ? '复制地址' : '复制配置'}
            </Button>
          </div>

          {/* iOS Segmented Tab Switcher */}
          <Segmented
            block
            value={activeTab}
            onChange={(v) => setActiveTab(v as DrawerTab)}
            options={[
              { value: 'access', label: '权限与项目' },
              { value: 'setup', label: '接入配置' },
              { value: 'more', label: '活动与高级' },
            ]}
          />

          {activeTab === 'access' && (
            <AccessSection
              connection={connection}
              policies={policies}
              workspaces={workspaces}
              accessibleFolders={accessibleFolders}
              currentPolicy={currentPolicy}
              policyId={policyId}
              allowedWs={allowedWs}
              isDisabled={isDisabled}
              onChangePolicy={onChangePolicy}
              onChangeWorkspaces={onChangeWorkspaces}
              onChangeOAuthConfig={onChangeOAuthConfig}
              onReload={onReload}
              onCloseDrawer={onClose}
            />
          )}

          {activeTab === 'setup' && (
            <SetupSection connection={connection} mcpUrl={mcpUrl} secretText={secretText} />
          )}

          {activeTab === 'more' && (
            <div className="mb-stack-24">
              <RecentActivitySection connName={connName} records={recentRecords} onClose={onClose} />
              <AdvancedSection
                connection={connection}
                mcpUrl={mcpUrl}
                secretText={secretText}
                primaryLinkedToken={primaryLinkedToken}
                activeRuntimeToken={activeRuntimeToken}
                onUpdateTokenMeta={onUpdateTokenMeta}
                onChangeOAuthConfig={onChangeOAuthConfig}
                onRevokeToken={onRevokeToken}
                onRestoreToken={onRestoreToken}
                onReload={onReload}
              />
            </div>
          )}
        </div>
      )}
    </DetailDrawer>
  );
}
