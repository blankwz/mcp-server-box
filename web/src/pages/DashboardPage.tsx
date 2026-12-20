import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { Button, Card, Skeleton, Space, Tooltip, message } from 'antd';
import {
  ArrowRightOutlined,
  CheckOutlined,
  CompassOutlined,
  CopyOutlined,
  EditOutlined,
  EyeOutlined,
  GlobalOutlined,
  PlayCircleOutlined,
  StopOutlined,
  WarningOutlined,
} from '@ant-design/icons';
import {
  AuditRecord,
  ManagedProcess,
  OAuthClientItem,
  ServerStatus,
  SnapshotItem,
  TokenItem,
  WorkspaceItem,
  apiFetch,
} from '../api';
import { EmptyState, RelativeTime, StatusDot } from '../components/ui';
import { AsyncQuestionsCard } from '../components/AsyncQuestionsCard';
import { useNavigation } from '../utils/navigation';
import { TOOL_VERB_MAP, extractTargetFromArgs } from '../utils/terminology';
import { FirstTimeWizard } from './home/FirstTimeWizard';

interface Props {
  status: ServerStatus | null;
  onRefreshStatus: () => void;
  onNavigate?: (page: string) => void;
}

function formatUptime(secs: number): string {
  if (!secs || secs < 0) return '刚刚启动';
  const d = Math.floor(secs / 86400);
  const h = Math.floor((secs % 86400) / 3600);
  const m = Math.floor((secs % 3600) / 60);
  if (d > 0) return `${d} 天 ${h} 小时`;
  if (h > 0) return `${h} 小时 ${m} 分钟`;
  if (m > 0) return `${m} 分钟`;
  return `${secs} 秒`;
}

export const DashboardPage: React.FC<Props> = ({ status, onRefreshStatus }) => {
  const { params, navigate, resumeAllAI, plugins } = useNavigation();
  const tunnelPluginEnabled = plugins.some((p) => p.id === 'tunnel' && p.enabled);

  const [workspaces, setWorkspaces] = useState<WorkspaceItem[]>([]);
  const [tokens, setTokens] = useState<TokenItem[]>([]);
  const [oauthClients, setOAuthClients] = useState<OAuthClientItem[]>([]);
  const [procs, setProcs] = useState<ManagedProcess[]>([]);
  const [recentAudits, setRecentAudits] = useState<AuditRecord[]>([]);
  const [snapshots, setSnapshots] = useState<SnapshotItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [wizardDismissed, setWizardDismissed] = useState(false);
  const [copiedUrl, setCopiedUrl] = useState(false);

  const origin =
    window.location.origin && window.location.origin !== 'null'
      ? window.location.origin
      : 'http://127.0.0.1:8787';
  const mcpUrl = `${origin}/mcp`;

  const loadAll = useCallback(async () => {
    setLoading(true);
    try {
      const [wsData, tokData, oaData, pData, aData, sData] = await Promise.all([
        apiFetch<WorkspaceItem[]>('/api/admin/workspaces'),
        apiFetch<TokenItem[]>('/api/admin/tokens'),
        apiFetch<OAuthClientItem[]>('/api/admin/oauth-clients'),
        apiFetch<ManagedProcess[]>('/api/admin/processes'),
        apiFetch<AuditRecord[]>('/api/admin/audits?limit=60'),
        apiFetch<SnapshotItem[]>('/api/admin/snapshots?limit=60'),
      ]);
      setWorkspaces(wsData);
      setTokens(tokData);
      setOAuthClients(oaData);
      setProcs(pData);
      setRecentAudits(aData);
      setSnapshots(sData);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    loadAll();
  }, [loadAll]);

  const oauthTokenNameSet = useMemo(
    () => new Set(oauthClients.map((c) => `oauth:${c.name}`)),
    [oauthClients]
  );
  const activeConnCount =
    tokens.filter((t) => !t.revoked && !oauthTokenNameSet.has(t.name)).length +
    oauthClients.length;
  const pendingUndoCount = snapshots.filter((s) => !s.rolled_back).length;

  const needsWizard =
    !loading &&
    (params.wizard === '1' || (!wizardDismissed && (workspaces.length === 0 || activeConnCount === 0)));

  const attentionItems = useMemo(() => {
    const items: { key: string; text: string; actionLabel: string; onClick: () => void }[] = [];

    const oneHourAgo = Date.now() - 3600 * 1000;
    const recentBlocked = recentAudits.filter((a) => {
      if (a.status !== 'blocked') return false;
      if (
        a.tool_name === 'mcp_http_auth' &&
        (a.error_message || '').includes('missing Bearer token')
      ) {
        return false;
      }
      const ms = new Date(a.timestamp).getTime();
      return !Number.isNaN(ms) && ms >= oneHourAgo;
    }).length;
    if (recentBlocked > 0) {
      items.push({
        key: 'blocked',
        text: `近 1 小时有 ${recentBlocked} 次操作被拦下`,
        actionLabel: '查看原因',
        onClick: () => navigate('activity', { filter: 'blocked', time: '1h' }),
      });
    }

    const soonDays = 7 * 86400 * 1000;
    for (const t of tokens) {
      if (t.revoked || !t.expires_at) continue;
      const diff = new Date(t.expires_at).getTime() - Date.now();
      if (diff > 0 && diff <= soonDays) {
        const days = Math.max(1, Math.ceil(diff / 86400000));
        items.push({
          key: `exp:${t.id}`,
          text: `连接「${t.name}」将在 ${days} 天后过期`,
          actionLabel: '查看连接',
          onClick: () => navigate('connections', { conn: t.name }),
        });
        break;
      }
    }

    const runningCount = procs.filter((p) => p.status === 'running').length;
    if (runningCount > 0) {
      items.push({
        key: 'procs',
        text: `有 ${runningCount} 个后台程序仍在运行`,
        actionLabel: '查看程序',
        onClick: () => navigate('activity'),
      });
    }

    return items.slice(0, 3);
  }, [recentAudits, tokens, procs, navigate]);

  const handleCopyUrl = async () => {
    try {
      await navigator.clipboard.writeText(mcpUrl);
      setCopiedUrl(true);
      window.setTimeout(() => setCopiedUrl(false), 1500);
    } catch {
      message.error('复制失败');
    }
  };

  if (needsWizard) {
    return (
      <FirstTimeWizard
        existingFolders={workspaces}
        mcpUrl={mcpUrl}
        onDismiss={() => {
          setWizardDismissed(true);
          if (params.wizard) navigate('home');
        }}
        onCompleted={() => {
          setWizardDismissed(true);
          if (params.wizard) navigate('home');
          loadAll();
          onRefreshStatus();
        }}
      />
    );
  }

  return (
    <Space direction="vertical" size={20} style={{ width: '100%' }}>
      {/* 1. 状态横条 */}
      {status?.kill_switch ? (
        <div
          className="surface-error"
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 12,
            flexWrap: 'wrap',
          }}
        >
          <Space size={8}>
            <WarningOutlined className="text-error text-16" />
            <span className="text-14 fw-500 text-error">所有 AI 已暂停</span>
          </Space>
          <Button type="primary" danger size="small" onClick={resumeAllAI}>
            恢复
          </Button>
        </div>
      ) : (
        <Card styles={{ body: { padding: '12px 20px' } }}>
          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              gap: 12,
              flexWrap: 'wrap',
            }}
          >
            <Space size={12} wrap>
              <StatusDot status="ok" label="运行中" />
              <span className="text-13 text-secondary">
                已运行 {formatUptime(status?.uptime_secs ?? 0)}
              </span>
              <span className="text-tertiary">·</span>
              <code className="font-mono text-12 text-primary">{mcpUrl}</code>
              <Tooltip title={copiedUrl ? '已复制' : '复制服务地址'}>
                <Button
                  type="text"
                  size="small"
                  icon={copiedUrl ? <CheckOutlined className="text-success" /> : <CopyOutlined />}
                  onClick={handleCopyUrl}
                />
              </Tooltip>
              {tunnelPluginEnabled && (
                <>
                  <span className="text-tertiary">·</span>
                  {status?.tunnel?.running ? (
                    <Space size={4}>
                      <GlobalOutlined style={{ color: '#16a34a' }} />
                      <span className="text-12 fw-500" style={{ color: '#15803d' }}>
                        {status.tunnel.public_url ? '公网穿透已连接' : '内网穿透运行中'}
                      </span>
                      {status.tunnel.public_url && (
                        <>
                          <code className="font-mono text-12 text-primary">
                            {status.tunnel.public_url}
                          </code>
                          <Tooltip title="复制公网地址">
                            <Button
                              type="text"
                              size="small"
                              icon={<CopyOutlined />}
                              onClick={() => {
                                navigator.clipboard?.writeText(status.tunnel!.public_url!);
                                message.success('已复制公网访问地址');
                              }}
                            />
                          </Tooltip>
                        </>
                      )}
                    </Space>
                  ) : (
                    <Button
                      type="link"
                      size="small"
                      icon={<GlobalOutlined />}
                      style={{ padding: 0, height: 'auto', fontSize: 12, color: 'var(--text-secondary)' }}
                      onClick={() => navigate('plugin', { id: 'tunnel' })}
                    >
                      内网穿透未启动
                    </Button>
                  )}
                </>
              )}
            </Space>
            <Space size={8}>
              <Button size="small" icon={<CompassOutlined />} onClick={() => navigate('home', { wizard: '1' })}>
                使用向导
              </Button>
              <Button type="primary" size="small" onClick={() => navigate('connections', { action: 'new' })}>
                连接新的 AI
              </Button>
            </Space>
          </div>
        </Card>
      )}

      {/* 2. 统一心智模型关系图 */}
      <Card
        title="工作原理与当前概览"
        extra={
          <span className="text-12 text-secondary">点击任意节点直达管理页面</span>
        }
      >
        {loading ? (
          <Skeleton active paragraph={{ rows: 2 }} />
        ) : (
          <div className="mental-model-flow">
            <div className="mental-model-node" onClick={() => navigate('connections')}>
              <div className="text-12 text-secondary">AI 应用连接</div>
              <div className="text-16 fw-600 text-primary" style={{ marginTop: 4 }}>
                {activeConnCount} 个连接
              </div>
            </div>
            <ArrowRightOutlined className="mental-model-arrow" />
            <div className="mental-model-node" onClick={() => navigate('policies')}>
              <div className="text-12 text-secondary">遵守权限方案</div>
              <div className="text-16 fw-600 text-primary" style={{ marginTop: 4 }}>
                只看 / 可修改 / 完全
              </div>
            </div>
            <ArrowRightOutlined className="mental-model-arrow" />
            <div className="mental-model-node" onClick={() => navigate('folders')}>
              <div className="text-12 text-secondary">访问项目文件夹</div>
              <div className="text-16 fw-600 text-primary" style={{ marginTop: 4 }}>
                {workspaces.length} 个文件夹
              </div>
            </div>
            <ArrowRightOutlined className="mental-model-arrow" />
            <div className="mental-model-node" onClick={() => navigate('activity')}>
              <div className="text-12 text-secondary">留下活动记录</div>
              <div className="text-16 fw-600 text-primary" style={{ marginTop: 4 }}>
                近期 {recentAudits.length} 条
              </div>
            </div>
            <ArrowRightOutlined className="mental-model-arrow" />
            <div
              className="mental-model-node"
              onClick={() => navigate('activity', { filter: 'undoable' })}
            >
              <div className="text-12 text-secondary">文件改动可撤销</div>
              <div className="text-16 fw-600 text-primary" style={{ marginTop: 4 }}>
                {pendingUndoCount} 处可撤销
              </div>
            </div>
          </div>
        )}
      </Card>

      {/* 3. 需要你处理（有事项才显示，最多 3 条） */}
      {attentionItems.length > 0 && (
        <Card title="需要你处理">
          <Space direction="vertical" size={10} style={{ width: '100%' }}>
            {attentionItems.map((item) => (
              <div
                key={item.key}
                className="surface-warn"
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 12,
                }}
              >
                <span className="text-13 text-primary">{item.text}</span>
                <Button size="small" type="link" onClick={item.onClick}>
                  {item.actionLabel} →
                </Button>
              </div>
            ))}
          </Space>
        </Card>
      )}

      {/* 4. 最近活动（最近 8 条自然语言） */}
      <Card
        title="最近活动"
        extra={
          <Button type="link" size="small" onClick={() => navigate('activity')}>
            查看全部 →
          </Button>
        }
      >
        {loading ? (
          <Skeleton active paragraph={{ rows: 5 }} />
        ) : recentAudits.length === 0 ? (
          <EmptyState
            title="AI 还没有做过任何事"
            description="连接成功后，它的每一次查看、修改和命令运行都会显示在这里。"
            action={
              <Button type="primary" onClick={() => navigate('connections', { action: 'new' })}>
                连接新的 AI
              </Button>
            }
          />
        ) : (
          <div>
            {recentAudits.slice(0, 8).map((rec) => {
              const meta = TOOL_VERB_MAP[rec.tool_name] || {
                verb: `调用了 ${rec.tool_name}`,
                category: 'system',
              };
              const target = extractTargetFromArgs(rec.args_summary);
              const isOAuthProbe =
                rec.status === 'challenge' ||
                (rec.tool_name === 'mcp_http_auth' &&
                  (rec.error_message || '').includes('missing Bearer token'));
              const isBlocked = !isOAuthProbe && rec.status === 'blocked';
              const icon = isOAuthProbe ? (
                <EyeOutlined className="text-secondary" />
              ) : isBlocked ? (
                <StopOutlined className="text-error" />
              ) : meta.category === 'write' ? (
                <EditOutlined className="text-accent" />
              ) : meta.category === 'exec' ? (
                <PlayCircleOutlined className="text-warning" />
              ) : (
                <EyeOutlined className="text-secondary" />
              );

              return (
                <div
                  key={rec.id}
                  className="timeline-row"
                  style={{ cursor: 'pointer' }}
                  onClick={() => navigate('activity')}
                >
                  <Space size={10} wrap>
                    {icon}
                    {isOAuthProbe ? (
                      <span className="text-13 text-secondary">
                        客户端发起了 OAuth 授权探测 <code className="font-mono text-12">/mcp</code>（已引导授权）
                      </span>
                    ) : (
                      <span className="text-13 text-primary">
                        <Button
                          type="link"
                          size="small"
                          style={{ padding: 0, height: 'auto' }}
                          onClick={(e) => {
                            e.stopPropagation();
                            navigate('connections', { conn: rec.token_name });
                          }}
                        >
                          {rec.token_name}
                        </Button>{' '}
                        {isBlocked ? '尝试' : ''}
                        {meta.verb}
                        {rec.workspace && (
                          <>
                            {' '}
                            <Button
                              type="link"
                              size="small"
                              style={{ padding: 0, height: 'auto' }}
                              onClick={(e) => {
                                e.stopPropagation();
                                navigate('folders', { folder: rec.workspace });
                              }}
                            >
                              {rec.workspace}
                            </Button>
                          </>
                        )}
                        {target && (
                          <>
                            {rec.workspace ? ' / ' : ' '}
                            <code className="font-mono text-12 text-secondary">{target}</code>
                          </>
                        )}
                        {isBlocked && <span className="text-error">，被拦下</span>}
                      </span>
                    )}
                  </Space>
                  <RelativeTime value={rec.timestamp} />
                </div>
              );
            })}
          </div>
        )}
      </Card>
      <AsyncQuestionsCard />
    </Space>
  );
};
