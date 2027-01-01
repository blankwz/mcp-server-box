import { useEffect, useState } from 'react';
import { Button, Checkbox, Input, InputNumber, Select, Switch, message } from 'antd';
import {
  CheckOutlined,
  CopyOutlined,
  EyeInvisibleOutlined,
  EyeOutlined,
  SaveOutlined,
} from '@ant-design/icons';
import { TokenItem, apiFetch } from '../../api';
import { CopyText, KeyValueList, RelativeTime, Section, StatusChip } from '../../components/ui';
import type { UnifiedConnection } from './ConnectionDetailDrawer';
import styles from './tokens.module.css';

export interface AdvancedSectionProps {
  connection: UnifiedConnection;
  mcpUrl: string;
  secretText: string;
  primaryLinkedToken: TokenItem | null;
  activeRuntimeToken: TokenItem | null;
  onUpdateTokenMeta?: (
    tokenId: string,
    patch: { name?: string; app_name?: string; account?: string; ip_whitelist?: string[] }
  ) => Promise<void>;
  onChangeOAuthConfig?: (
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
  ) => Promise<void>;
  onRevokeToken?: (tokenId: string) => Promise<void>;
  onRestoreToken?: (tokenId: string) => Promise<void>;
  onReload: () => void;
}

export function AdvancedSection({
  connection,
  mcpUrl,
  secretText,
  primaryLinkedToken,
  activeRuntimeToken,
  onUpdateTokenMeta,
  onChangeOAuthConfig,
  onRevokeToken,
  onRestoreToken,
  onReload,
}: AdvancedSectionProps) {
  const [revealSecret, setRevealSecret] = useState(false);
  const [showOAuthCreds, setShowOAuthCreds] = useState(false);
  const [copiedSec, setCopiedSec] = useState(false);
  const [customDays, setCustomDays] = useState<number | null>(30);
  const [savingExpires, setSavingExpires] = useState(false);
  const [savingProfile, setSavingProfile] = useState(false);
  const [savingMeta, setSavingMeta] = useState(false);

  const [editName, setEditName] = useState(connection.item.name);
  const [editAppName, setEditAppName] = useState(connection.item.app_name || '');
  const [editAccount, setEditAccount] = useState(connection.item.account || '');
  const [editIpList, setEditIpList] = useState<string[]>(
    connection.kind === 'token' ? connection.item.ip_whitelist || [] : []
  );
  const [editRedirectUris, setEditRedirectUris] = useState<string[]>(
    connection.kind === 'oauth' ? connection.item.redirect_uris || [] : []
  );

  const connIdKey =
    connection.kind === 'token' ? connection.item.id : connection.item.client_id;

  const origIpsJson = JSON.stringify(
    connection.kind === 'token' ? connection.item.ip_whitelist || [] : []
  );
  const origRedirectsJson = JSON.stringify(
    connection.kind === 'oauth' ? connection.item.redirect_uris || [] : []
  );

  useEffect(() => {
    setEditName(connection.item.name);
    setEditAppName(connection.item.app_name || '');
    setEditAccount(connection.item.account || '');
    setEditIpList(connection.kind === 'token' ? connection.item.ip_whitelist || [] : []);
    setEditRedirectUris(connection.kind === 'oauth' ? connection.item.redirect_uris || [] : []);
  }, [
    connIdKey,
    connection.item.name,
    connection.item.app_name,
    connection.item.account,
    connection.kind,
    origIpsJson,
    origRedirectsJson,
  ]);

  const origIps = connection.kind === 'token' ? connection.item.ip_whitelist || [] : [];
  const origRedirects = connection.kind === 'oauth' ? connection.item.redirect_uris || [] : [];
  const metaDirty =
    editName.trim() !== connection.item.name ||
    editAppName.trim() !== (connection.item.app_name || '') ||
    editAccount.trim() !== (connection.item.account || '') ||
    (connection.kind === 'token' && JSON.stringify(editIpList) !== JSON.stringify(origIps)) ||
    (connection.kind === 'oauth' &&
      JSON.stringify(editRedirectUris) !== JSON.stringify(origRedirects));

  const handleSaveMeta = async () => {
    if (!editName.trim()) {
      message.warning('卡片名称不能为空');
      return;
    }
    setSavingMeta(true);
    try {
      if (connection.kind === 'token' && onUpdateTokenMeta) {
        await onUpdateTokenMeta(connection.item.id, {
          name: editName.trim(),
          app_name: editAppName.trim(),
          account: editAccount.trim(),
          ip_whitelist: editIpList,
        });
      } else if (connection.kind === 'oauth' && onChangeOAuthConfig) {
        await onChangeOAuthConfig(connection.item.client_id, {
          name: editName.trim(),
          app_name: editAppName.trim(),
          account: editAccount.trim(),
          redirect_uris: editRedirectUris,
        });
      }
    } finally {
      setSavingMeta(false);
    }
  };

  const handleUpdateProfile = async (profile: string) => {
    if (!activeRuntimeToken) return;
    setSavingProfile(true);
    try {
      await apiFetch(`/api/admin/tokens/${activeRuntimeToken.id}/profile`, {
        method: 'PUT',
        body: JSON.stringify({ tool_profile: profile }),
      });
      message.success(`已更新工具集裁剪为 ${profile || 'full'}`);
      onReload();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '更新工具集失败');
    } finally {
      setSavingProfile(false);
    }
  };

  const handleUpdateAuthCompat = async (patch: {
    allow_url_token?: boolean;
    allow_basic_auth?: boolean;
  }) => {
    if (!activeRuntimeToken) return;
    setSavingProfile(true);
    try {
      await apiFetch(`/api/admin/tokens/${activeRuntimeToken.id}/auth-compat`, {
        method: 'PUT',
        body: JSON.stringify(patch),
      });
      message.success('已更新令牌认证兼容策略');
      onReload();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '更新认证兼容策略失败');
    } finally {
      setSavingProfile(false);
    }
  };

  const handleCopySecret = async () => {
    try {
      await navigator.clipboard.writeText(secretText);
      setCopiedSec(true);
      window.setTimeout(() => setCopiedSec(false), 1500);
    } catch {
      message.error('复制失败');
    }
  };

  const handleUpdateExpires = async (days: number | null) => {
    if (!activeRuntimeToken) return;
    setSavingExpires(true);
    try {
      await apiFetch(`/api/admin/tokens/${activeRuntimeToken.id}/expires`, {
        method: 'PUT',
        body: JSON.stringify({ expires_in_days: days }),
      });
      message.success(days ? `已更新有效期为 ${days} 天后过期` : '已更新为永不过期');
      onReload();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '更新有效期失败');
    } finally {
      setSavingExpires(false);
    }
  };

  const items = [
    {
      key: 'url',
      label: '服务地址',
      value: <CopyText text={mcpUrl} />,
    },
    ...(connection.kind === 'oauth'
      ? [
          {
            key: 'oauth-creds-toggle',
            label: '手动 OAuth 凭证',
            value: (
              <Checkbox
                checked={showOAuthCreds}
                onChange={(e) => setShowOAuthCreds(e.target.checked)}
              >
                <span className="mb-text-xs">
                  显示 Client ID 与 Client Secret（默认自动回调，一般无需填写）
                </span>
              </Checkbox>
            ),
          },
          ...(connection.item.client_secret_prefix
            ? [
                {
                  key: 'oauth-auto-approve',
                  label: '免二次密码回调',
                  value: (
                    <div className="mb-row">
                      <Switch
                        size="small"
                        checked={!!connection.item.auto_approve}
                        onChange={(checked) => {
                          if (onChangeOAuthConfig) {
                            void onChangeOAuthConfig(connection.item.client_id, {
                              auto_approve: checked,
                            });
                          }
                        }}
                      />
                      <span className="mb-text-xs mb-muted">
                        预建密钥客户端走回调时免输管理员密码直接放行
                      </span>
                    </div>
                  ),
                },
              ]
            : []),
          ...(showOAuthCreds
            ? [
                {
                  key: 'cid',
                  label: 'Client ID',
                  value: <CopyText text={connection.item.client_id} />,
                },
                {
                  key: 'secret',
                  label: 'Client Secret',
                  value: (
                    <div className="mb-row">
                      <code className="mb-mono mb-text-xs">
                        {revealSecret ? secretText : `${secretText.slice(0, 8)}••••`}
                      </code>
                      <Button
                        size="small"
                        type="text"
                        aria-label={revealSecret ? '隐藏 Client Secret' : '显示 Client Secret'}
                        icon={revealSecret ? <EyeInvisibleOutlined /> : <EyeOutlined />}
                        onClick={() => setRevealSecret((v) => !v)}
                      />
                      <Button
                        size="small"
                        type="text"
                        aria-label="复制 Client Secret"
                        icon={copiedSec ? <CheckOutlined /> : <CopyOutlined />}
                        onClick={() => void handleCopySecret()}
                      />
                    </div>
                  ),
                },
              ]
            : []),
        ]
      : [
          {
            key: 'secret',
            label: '连接密钥',
            value: (
              <div className="mb-row">
                <code className="mb-mono mb-text-xs">
                  {revealSecret ? secretText : `${secretText.slice(0, 8)}••••`}
                </code>
                <Button
                  size="small"
                  type="text"
                  aria-label={revealSecret ? '隐藏连接密钥' : '显示连接密钥'}
                  icon={revealSecret ? <EyeInvisibleOutlined /> : <EyeOutlined />}
                  onClick={() => setRevealSecret((v) => !v)}
                />
                <Button
                  size="small"
                  type="text"
                  aria-label="复制连接密钥"
                  icon={copiedSec ? <CheckOutlined /> : <CopyOutlined />}
                  onClick={() => void handleCopySecret()}
                />
              </div>
            ),
          },
        ]),
    {
      key: 'created',
      label: '创建时间',
      value: <RelativeTime value={connection.item.created_at} />,
    },
    ...(connection.kind === 'oauth'
      ? [
          {
            key: 'oauth-status',
            label: '授权状态',
            value: primaryLinkedToken ? (
              <div className="mb-row-wrap">
                <StatusChip tone={primaryLinkedToken.revoked ? 'neutral' : 'success'} dot>
                  {primaryLinkedToken.revoked ? '已停用授权' : '已授权运行中'}
                </StatusChip>
                {!primaryLinkedToken.revoked && onRevokeToken && (
                  <Button
                    size="small"
                    danger
                    type="link"
                    onClick={() => void onRevokeToken(primaryLinkedToken.id)}
                  >
                    停用授权
                  </Button>
                )}
                {primaryLinkedToken.revoked && onRestoreToken && (
                  <Button
                    size="small"
                    type="link"
                    onClick={() => void onRestoreToken(primaryLinkedToken.id)}
                  >
                    重新启用
                  </Button>
                )}
              </div>
            ) : (
              <StatusChip tone="accent">待授权（完成 OAuth 授权后自动签发）</StatusChip>
            ),
          },
        ]
      : []),
    ...(activeRuntimeToken
      ? [
          {
            key: 'expires',
            label: '过期时间',
            value: (
              <div className="mb-stack-8">
                <div>
                  {activeRuntimeToken.expires_at ? (
                    <RelativeTime value={activeRuntimeToken.expires_at} />
                  ) : (
                    <span className="mb-text-xs">永不过期</span>
                  )}
                </div>
                <div className="mb-row-wrap">
                  <Button
                    size="small"
                    loading={savingExpires}
                    onClick={() => void handleUpdateExpires(null)}
                  >
                    设为永不过期
                  </Button>
                  <Button
                    size="small"
                    loading={savingExpires}
                    onClick={() => void handleUpdateExpires(7)}
                  >
                    7 天
                  </Button>
                  <Button
                    size="small"
                    loading={savingExpires}
                    onClick={() => void handleUpdateExpires(30)}
                  >
                    30 天
                  </Button>
                  <InputNumber
                    size="small"
                    min={1}
                    max={3650}
                    className={styles.expiresInput}
                    value={customDays}
                    onChange={setCustomDays}
                  />
                  <Button
                    size="small"
                    loading={savingExpires}
                    disabled={!customDays}
                    onClick={() => customDays && void handleUpdateExpires(customDays)}
                  >
                    应用天数
                  </Button>
                </div>
              </div>
            ),
          },
          {
            key: 'tool_profile',
            label: '工具集裁剪',
            value: (
              <Select
                size="small"
                loading={savingProfile}
                value={activeRuntimeToken.tool_profile || 'full'}
                onChange={(v) => void handleUpdateProfile(v)}
                options={[
                  { label: '完整工具集 (full)', value: 'full' },
                  { label: '日常办公安全档 (daily-office)', value: 'daily-office' },
                  { label: '核心研发 (coding-core)', value: 'coding-core' },
                  { label: '只读运维 (ops-readonly)', value: 'ops-readonly' },
                  { label: '巡检与 Bot (patrol-only)', value: 'patrol-only' },
                  { label: '桌面自动化 (desktop-rpa)', value: 'desktop-rpa' },
                ]}
              />
            ),
          },
          {
            key: 'auth_compat',
            label: '认证兼容模式',
            value: (
              <div className="mb-stack-8">
                <div className="mb-row-wrap">
                  <Switch
                    size="small"
                    loading={savingProfile}
                    checked={Boolean(activeRuntimeToken.allow_url_token)}
                    onChange={(checked) => void handleUpdateAuthCompat({ allow_url_token: checked })}
                  />
                  <span className="mb-text-xs">
                    允许 URL-Token (<code className="mb-mono">?token=</code>，进日志前自动剥离)
                  </span>
                </div>
                <div className="mb-row-wrap">
                  <Switch
                    size="small"
                    loading={savingProfile}
                    checked={Boolean(activeRuntimeToken.allow_basic_auth)}
                    onChange={(checked) => void handleUpdateAuthCompat({ allow_basic_auth: checked })}
                  />
                  <span className="mb-text-xs">
                    允许 HTTP Basic Auth (用户名任意，密码填令牌)
                  </span>
                </div>
              </div>
            ),
          },
          {
            key: 'ip',
            label: 'IP 限制',
            value:
              connection.kind === 'token' ? (
                <Select
                  mode="tags"
                  open={false}
                  suffixIcon={null}
                  size="small"
                  className="mb-w-full"
                  value={editIpList}
                  onChange={setEditIpList}
                  placeholder="留空不限制，例如 127.0.0.1"
                />
              ) : activeRuntimeToken.ip_whitelist?.length ? (
                activeRuntimeToken.ip_whitelist.join(', ')
              ) : (
                '不限制'
              ),
          },
        ]
      : []),
    ...(connection.kind === 'oauth'
      ? [
          {
            key: 'redirect',
            label: '回调地址',
            value: (
              <Select
                mode="tags"
                open={false}
                suffixIcon={null}
                size="small"
                className="mb-w-full"
                value={editRedirectUris}
                onChange={setEditRedirectUris}
                placeholder="留空自动允许标准 HTTPS 回调"
              />
            ),
          },
        ]
      : []),
  ];

  return (
    <Section
      title="1. 高级信息与基础设置"
      actions={
        <Button
          type="primary"
          size="small"
          icon={<SaveOutlined />}
          disabled={!metaDirty}
          loading={savingMeta}
          onClick={() => void handleSaveMeta()}
        >
          保存修改
        </Button>
      }
    >
      <div className="mb-stack-12">
        <div className={styles.optionGrid3}>
          <div>
            <div className={styles.fieldLabel}>卡片名称</div>
            <Input
              size="small"
              value={editName}
              onChange={(e) => setEditName(e.target.value)}
              placeholder="连接名称"
            />
          </div>
          <div>
            <div className={styles.fieldLabel}>App 名称（可选）</div>
            <Input
              size="small"
              value={editAppName}
              onChange={(e) => setEditAppName(e.target.value)}
              placeholder="例如 Cursor / Gemini"
            />
          </div>
          <div>
            <div className={styles.fieldLabel}>账号（可选）</div>
            <Input
              size="small"
              value={editAccount}
              onChange={(e) => setEditAccount(e.target.value)}
              placeholder="例如 work@gmail.com"
            />
          </div>
        </div>

        <KeyValueList columns={1} items={items} />
      </div>
    </Section>
  );
}
