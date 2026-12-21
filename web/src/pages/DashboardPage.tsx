import { useCallback, useEffect, useMemo, useState } from 'react';
import { Button } from 'antd';
import {
  EditOutlined,
  EyeOutlined,
  FolderOutlined,
  PlayCircleOutlined,
  PlusOutlined,
  RollbackOutlined,
  StopOutlined,
  ThunderboltOutlined,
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
import { AsyncQuestionsCard } from '../components/AsyncQuestionsCard';
import { PatrolAndWorkersCard } from '../components/PatrolAndWorkersCard';
import { formatUptime, resolveLocalMcpUrl } from '../components/shell';
import {
  Banner,
  EmptyState,
  ListSkeleton,
  MetricInline,
  MetricRow,
  RelativeTime,
  Section,
  StatusChip,
  StatusDot,
} from '../components/ui';
import { useNavigation } from '../utils/navigation';
import { TOOL_VERB_MAP, extractTargetFromArgs } from '../utils/terminology';
import styles from './DashboardPage.module.css';
import { FirstTimeWizard } from './home/FirstTimeWizard';

export interface DashboardPageProps {
  status: ServerStatus | null;
  onRefreshStatus: () => void;
  onNavigate?: (page: string) => void;
}

function getGreeting(): string {
  const hour = new Date().getHours();
  if (hour < 6) return '夜深了';
  if (hour < 12) return '早上好';
  if (hour < 14) return '中午好';
  if (hour < 18) return '下午好';
  return '晚上好';
}

function isSameLocalDay(isoStr: string, ref: Date): boolean {
  const d = new Date(isoStr);
  if (Number.isNaN(d.getTime())) return false;
  return (
    d.getFullYear() === ref.getFullYear() &&
    d.getMonth() === ref.getMonth() &&
    d.getDate() === ref.getDate()
  );
}

function isNoiseAuthProbe(rec: AuditRecord): boolean {
  return (
    rec.status === 'challenge' ||
    (rec.tool_name === 'mcp_http_auth' && (rec.error_message || '').includes('missing Bearer token'))
  );
}

export function DashboardPage({ status, onRefreshStatus }: DashboardPageProps) {
  const { params, navigate } = useNavigation();

  const [workspaces, setWorkspaces] = useState<WorkspaceItem[]>([]);
  const [tokens, setTokens] = useState<TokenItem[]>([]);
  const [oauthClients, setOAuthClients] = useState<OAuthClientItem[]>([]);
  const [procs, setProcs] = useState<ManagedProcess[]>([]);
  const [audits, setAudits] = useState<AuditRecord[]>([]);
  const [snapshots, setSnapshots] = useState<SnapshotItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [wizardDismissed, setWizardDismissed] = useState(false);

  const mcpUrl = resolveLocalMcpUrl(status);

  const loadAll = useCallback(async (isInitial = false) => {
    if (isInitial) setLoading(true);
    setLoadError(null);
    try {
      const [wsData, tokData, oaData, pData, aData, sData] = await Promise.all([
        apiFetch<WorkspaceItem[]>('/api/admin/workspaces'),
        apiFetch<TokenItem[]>('/api/admin/tokens'),
        apiFetch<OAuthClientItem[]>('/api/admin/oauth-clients'),
        apiFetch<ManagedProcess[]>('/api/admin/processes'),
        apiFetch<AuditRecord[]>('/api/admin/audits?limit=200'),
        apiFetch<SnapshotItem[]>('/api/admin/snapshots?limit=100'),
      ]);
      setWorkspaces(wsData);
      setTokens(tokData);
      setOAuthClients(oaData);
      setProcs(pData);
      setAudits(aData);
      setSnapshots(sData);
    } catch (e: unknown) {
      setLoadError(e instanceof Error ? e.message : '无法加载首页数据');
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadAll(true);
  }, [loadAll]);

  const oauthTokenNameSet = useMemo(
    () => new Set(oauthClients.map((c) => `oauth:${c.name}`)),
    [oauthClients]
  );

  const totalConnCount =
    tokens.filter((t) => !t.revoked && !oauthTokenNameSet.has(t.name)).length +
    oauthClients.length;

  const { todayCallCount, todayBlockedCount, todayActiveConnCount } = useMemo(() => {
    const now = new Date();
    let calls = 0;
    let blocked = 0;
    const activeConns = new Set<string>();
    for (const a of audits) {
      if (isNoiseAuthProbe(a)) continue;
      if (!isSameLocalDay(a.timestamp, now)) continue;
      calls += 1;
      if (a.status === 'blocked') blocked += 1;
      if (a.token_name) activeConns.add(a.token_name);
    }
    return {
      todayCallCount: calls,
      todayBlockedCount: blocked,
      todayActiveConnCount: activeConns.size,
    };
  }, [audits]);

  const pendingUndoCount = useMemo(
    () => snapshots.filter((s) => !s.rolled_back).length,
    [snapshots]
  );

  const needsWizard =
    !loading &&
    !loadError &&
    (params.wizard === '1' ||
      (!wizardDismissed && (workspaces.length === 0 || totalConnCount === 0)));

  const attentionItems = useMemo(() => {
    const items: Array<{ key: string; text: string; actionLabel: string; onClick: () => void }> = [];

    const oneHourAgo = Date.now() - 3600 * 1000;
    const recentBlocked = audits.filter((a) => {
      if (a.status !== 'blocked' || isNoiseAuthProbe(a)) return false;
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
          actionLabel: '去查看',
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
  }, [audits, tokens, procs, navigate]);

  const recentProjects = useMemo(() => {
    const lastActiveMap = new Map<string, string>();
    for (const a of audits) {
      if (a.workspace && !lastActiveMap.has(a.workspace)) {
        lastActiveMap.set(a.workspace, a.timestamp);
      }
    }
    return [...workspaces]
      .map((ws) => ({
        ws,
        lastActiveAt: lastActiveMap.get(ws.name) || null,
      }))
      .sort((a, b) => {
        if (a.lastActiveAt && b.lastActiveAt) {
          return new Date(b.lastActiveAt).getTime() - new Date(a.lastActiveAt).getTime();
        }
        if (a.lastActiveAt) return -1;
        if (b.lastActiveAt) return 1;
        return a.ws.name.localeCompare(b.ws.name);
      })
      .slice(0, 5);
  }, [workspaces, audits]);

  const recentActivity = useMemo(
    () => audits.filter((a) => !isNoiseAuthProbe(a)).slice(0, 8),
    [audits]
  );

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
          void loadAll(false);
          onRefreshStatus();
        }}
      />
    );
  }

  return (
    <div className={styles.root}>
      {/* 1. Greeting + Service Status Row (Card-less, single Primary CTA) */}
      <div className={styles.statusBar}>
        <div className={styles.statusLeft}>
          <span className={styles.greeting}>{getGreeting()}</span>
          <span className={styles.sep}>·</span>
          <StatusDot
            status={status?.kill_switch ? 'error' : 'ok'}
            label={
              status?.kill_switch
                ? '所有 AI 已暂停'
                : `运行中 ${formatUptime(status?.uptime_secs)}`
            }
          />
          <span className={styles.sep}>·</span>
          <span className="mb-text-sm mb-muted mb-tabular">
            今日 {todayActiveConnCount} 个连接活跃（共 {totalConnCount} 个已配置）
          </span>
        </div>

        <Button
          type="primary"
          icon={<PlusOutlined />}
          onClick={() => navigate('connections', { action: 'new' })}
        >
          连接新的 AI
        </Button>
      </div>

      {/* 2. Needs Your Attention (shown only when non-empty, <= 3 Banner rows) */}
      {attentionItems.length > 0 && (
        <div className={styles.attentionList}>
          {attentionItems.map((item) => (
            <Banner
              key={item.key}
              tone="warning"
              actions={
                <Button size="small" type="link" onClick={item.onClick}>
                  {item.actionLabel} →
                </Button>
              }
            >
              {item.text}
            </Banner>
          ))}
        </div>
      )}

      {/* 3. Inline Metric Row (verified single-request backend data sources only) */}
      <MetricRow>
        <MetricInline
          label="今日调用"
          value={todayCallCount}
          icon={<ThunderboltOutlined />}
          loading={loading}
          onClick={() => navigate('activity')}
        />
        <MetricInline
          label="今日被拦下"
          value={todayBlockedCount}
          icon={<StopOutlined />}
          loading={loading}
          onClick={() => navigate('activity', { filter: 'blocked' })}
        />
        <MetricInline
          label="可撤销改动"
          value={pendingUndoCount}
          icon={<RollbackOutlined />}
          loading={loading}
          onClick={() => navigate('activity', { filter: 'undoable' })}
        />
        <MetricInline
          label="项目文件夹"
          value={workspaces.length}
          icon={<FolderOutlined />}
          loading={loading}
          onClick={() => navigate('folders')}
        />
      </MetricRow>

      {loadError ? (
        <div className={styles.listBox}>
          <EmptyState
            error
            title="加载首页数据失败"
            description={loadError}
            onRetry={() => void loadAll(true)}
          />
        </div>
      ) : (
        <div className={styles.twoCol}>
          {/* 4L. Recent Activity (8 natural-language rows) */}
          <Section
            title="最近活动"
            actions={
              <Button type="link" size="small" onClick={() => navigate('activity')}>
                查看全部 →
              </Button>
            }
          >
            {loading ? (
              <ListSkeleton rows={4} />
            ) : recentActivity.length === 0 ? (
              <div className={styles.listBox}>
                <EmptyState
                  title="AI 还没有做过任何事"
                  description="连接成功后，它的每一次查看、修改与命令运行都会记录在这里。"
                />
              </div>
            ) : (
              <div className={styles.listBox}>
                {recentActivity.map((rec) => {
                  const meta = TOOL_VERB_MAP[rec.tool_name] || {
                    verb: `调用了 ${rec.tool_name}`,
                    category: 'system',
                  };
                  const target = extractTargetFromArgs(rec.args_summary);
                  const isBlocked = rec.status === 'blocked';
                  const icon = isBlocked ? (
                    <StopOutlined className="mb-danger" />
                  ) : meta.category === 'write' ? (
                    <EditOutlined className="mb-accent" />
                  ) : meta.category === 'exec' ? (
                    <PlayCircleOutlined className="mb-warning" />
                  ) : (
                    <EyeOutlined className="mb-muted" />
                  );

                  return (
                    <div
                      key={rec.id}
                      className={styles.listRow}
                      onClick={() => navigate('activity')}
                    >
                      <div className={styles.rowMain}>
                        <span className={styles.rowIcon}>{icon}</span>
                        <span className={styles.rowText}>
                          <button
                            type="button"
                            className={styles.inlineLink}
                            onClick={(e) => {
                              e.stopPropagation();
                              navigate('connections', { conn: rec.token_name });
                            }}
                          >
                            {rec.token_name}
                          </button>{' '}
                          {isBlocked ? '尝试' : ''}
                          {meta.verb}
                          {rec.workspace && (
                            <>
                              {' '}
                              <button
                                type="button"
                                className={styles.inlineLink}
                                onClick={(e) => {
                                  e.stopPropagation();
                                  navigate('folders', { folder: rec.workspace });
                                }}
                              >
                                {rec.workspace}
                              </button>
                            </>
                          )}
                          {target && (
                            <>
                              {rec.workspace ? ' / ' : ' '}
                              <code className={styles.targetCode}>{target}</code>
                            </>
                          )}
                          {isBlocked && <span className="mb-danger">，被拦下</span>}
                        </span>
                      </div>
                      <RelativeTime value={rec.timestamp} />
                    </div>
                  );
                })}
              </div>
            )}
          </Section>

          {/* 4R. My Projects (top 5 recent workspaces) */}
          <Section
            title="我的项目"
            actions={
              <Button type="link" size="small" onClick={() => navigate('folders')}>
                管理项目 →
              </Button>
            }
          >
            {loading ? (
              <ListSkeleton rows={4} />
            ) : recentProjects.length === 0 ? (
              <div className={styles.listBox}>
                <EmptyState
                  title="还没有添加项目文件夹"
                  description="添加本机目录后，AI 才能在权限范围内读取或修改它。"
                  action={
                    <Button onClick={() => navigate('folders')}>去添加项目</Button>
                  }
                />
              </div>
            ) : (
              <div className={styles.listBox}>
                {recentProjects.map(({ ws, lastActiveAt }) => {
                  const isRw = ws.permission === 'RW' && status?.mode === 'readwrite';
                  return (
                    <div
                      key={ws.name}
                      className={styles.listRow}
                      onClick={() => navigate('folders', { folder: ws.name })}
                    >
                      <div className={styles.projectInfo}>
                        <div className={styles.projectTop}>
                          <span className={styles.projectName}>{ws.name}</span>
                          <StatusChip tone={isRw ? 'accent' : 'neutral'}>
                            {ws.permission === 'RW' ? '可修改' : '只读'}
                          </StatusChip>
                        </div>
                        <span className={styles.projectPath} title={ws.path}>
                          {ws.path}
                        </span>
                      </div>
                      {lastActiveAt ? (
                        <RelativeTime value={lastActiveAt} />
                      ) : (
                        <span className="mb-text-xs mb-tertiary">暂无调用</span>
                      )}
                    </div>
                  );
                })}
              </div>
            )}
          </Section>
        </div>
      )}

      <AsyncQuestionsCard />
      <PatrolAndWorkersCard />
    </div>
  );
}
