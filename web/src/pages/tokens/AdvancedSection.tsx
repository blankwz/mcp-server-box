import { useState } from 'react';
import { Button, Collapse, InputNumber, Select, message } from 'antd';
import { CheckOutlined, CopyOutlined, EyeInvisibleOutlined, EyeOutlined } from '@ant-design/icons';
import { TokenItem, apiFetch } from '../../api';
import { CopyText, KeyValueList, RelativeTime, StatusChip } from '../../components/ui';
import type { UnifiedConnection } from './ConnectionDetailDrawer';
import styles from './tokens.module.css';

export interface AdvancedSectionProps {
  connection: UnifiedConnection;
  mcpUrl: string;
  secretText: string;
  primaryLinkedToken: TokenItem | null;
  activeRuntimeToken: TokenItem | null;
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
  onRevokeToken,
  onRestoreToken,
  onReload,
}: AdvancedSectionProps) {
  const [revealSecret, setRevealSecret] = useState(false);
  const [copiedSec, setCopiedSec] = useState(false);
  const [customDays, setCustomDays] = useState<number | null>(30);
  const [savingExpires, setSavingExpires] = useState(false);
  const [savingProfile, setSavingProfile] = useState(false);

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
            key: 'cid',
            label: 'Client ID',
            value: <CopyText text={connection.item.client_id} />,
          },
        ]
      : []),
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
            icon={revealSecret ? <EyeInvisibleOutlined /> : <EyeOutlined />}
            onClick={() => setRevealSecret((v) => !v)}
          />
          <Button
            size="small"
            type="text"
            icon={copiedSec ? <CheckOutlined /> : <CopyOutlined />}
            onClick={() => void handleCopySecret()}
          />
        </div>
      ),
    },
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
                <span className="mb-mono mb-text-xs mb-muted">{primaryLinkedToken.name}</span>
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
              <StatusChip tone="accent">待授权（网页端完成 OAuth 后自动签发）</StatusChip>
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
                  { label: '核心研发 (coding-core)', value: 'coding-core' },
                  { label: '只读运维 (ops-readonly)', value: 'ops-readonly' },
                  { label: '巡检与 Bot (patrol-only)', value: 'patrol-only' },
                  { label: '桌面自动化 (desktop-rpa)', value: 'desktop-rpa' },
                ]}
              />
            ),
          },
          {
            key: 'ip',
            label: 'IP 限制',
            value: activeRuntimeToken.ip_whitelist?.length
              ? activeRuntimeToken.ip_whitelist.join(', ')
              : '不限制',
          },
        ]
      : []),
    ...(connection.kind === 'oauth'
      ? [
          {
            key: 'redirect',
            label: '回调地址',
            value: connection.item.redirect_uris?.length
              ? connection.item.redirect_uris.join(', ')
              : '自动允许标准 HTTPS 回调',
          },
        ]
      : []),
  ];

  return (
    <Collapse
      size="small"
      items={[
        {
          key: 'advanced',
          label: '高级信息（有效期、密钥与访问限制）',
          children: <KeyValueList columns={1} items={items} />,
        },
      ]}
    />
  );
}
