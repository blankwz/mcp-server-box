import { useMemo } from 'react';
import { Button } from 'antd';
import { RedoOutlined, StopOutlined } from '@ant-design/icons';
import {
  AuditRecord,
  OAuthClientItem,
  PolicyProfile,
  TokenItem,
  WorkspaceItem,
} from '../../api';
import { ActionMenuItem, DetailDrawer, StatusChip } from '../../components/ui';
import { AccessSection } from './AccessSection';
import { AdvancedSection } from './AdvancedSection';
import { RecentActivitySection } from './RecentActivitySection';
import { SetupSection } from './SetupSection';

export type UnifiedConnection =
  | { kind: 'token'; item: TokenItem }
  | { kind: 'oauth'; item: OAuthClientItem; linkedTokens?: TokenItem[] };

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
          <div className="mb-row">
            {isOAuth && <StatusChip tone="accent">网页版连接</StatusChip>}
            <StatusChip tone={isDisabled ? 'neutral' : 'success'} dot>
              {isDisabled ? '已停用' : '正常'}
            </StatusChip>
          </div>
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
        <div className="mb-stack-24">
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
          />

          <SetupSection connection={connection} mcpUrl={mcpUrl} secretText={secretText} />

          <RecentActivitySection connName={connName} records={recentRecords} onClose={onClose} />
        </div>
      )}
    </DetailDrawer>
  );
}
