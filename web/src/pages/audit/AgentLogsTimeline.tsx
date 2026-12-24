import { useCallback, useEffect, useMemo, useState } from 'react';
import { Button, Pagination, Popconfirm, Select, Tooltip, message } from 'antd';
import {
  CopyOutlined,
  DeleteOutlined,
  DownOutlined,
  MessageOutlined,
  ReloadOutlined,
  RobotOutlined,
  UpOutlined,
  UserOutlined,
} from '@ant-design/icons';
import { WorkspaceItem, apiFetch } from '../../api';
import {
  EmptyState,
  FilterBar,
  ListSkeleton,
  RelativeTime,
  StatusChip,
} from '../../components/ui';
import {
  ListRow,
  StickyDayGroup,
  formatTimelineDay,
  formatTimelineHM,
} from './ListRow';
import styles from './audit.module.css';

export interface AgentConversationItem {
  id: number;
  timestamp: string;
  workspace: string;
  source_agent: string;
  token_name: string;
  session_key: string;
  direction: 'user_input' | 'agent_output' | 'note' | string;
  summary: string;
  content: string;
}

interface TurnGroup {
  key: string;
  timestamp: string;
  workspace: string;
  source_agent: string;
  session_key: string;
  entries: AgentConversationItem[];
}

export interface AgentLogsTimelineProps {
  workspace?: string;
}

export function AgentLogsTimeline({ workspace }: AgentLogsTimelineProps) {
  const [logs, setLogs] = useState<AgentConversationItem[]>([]);
  const [allWorkspaces, setAllWorkspaces] = useState<string[]>([]);
  const [loading, setLoading] = useState(true);
  const [keywordInput, setKeywordInput] = useState('');
  const [keyword, setKeyword] = useState('');
  const [wsFilter, setWsFilter] = useState<string>(workspace || '');
  const [dirFilter, setDirFilter] = useState<'all' | 'user_input' | 'agent_output' | 'note'>('all');
  const [page, setPage] = useState<number>(1);
  const [pageSize, setPageSize] = useState<number>(10);
  const [expandedTurns, setExpandedTurns] = useState<Record<string, boolean>>({});
  const [expandedIds, setExpandedIds] = useState<Record<number, boolean>>({});

  useEffect(() => {
    const timer = window.setTimeout(() => {
      setKeyword(keywordInput.trim());
      setPage(1);
    }, 300);
    return () => window.clearTimeout(timer);
  }, [keywordInput]);

  useEffect(() => {
    if (workspace) return;
    apiFetch<WorkspaceItem[]>('/api/admin/workspaces')
      .then((list) => setAllWorkspaces((list || []).map((w) => w.name).sort()))
      .catch(() => {});
  }, [workspace]);

  const loadLogs = useCallback(async () => {
    setLoading(true);
    try {
      const qs = new URLSearchParams();
      qs.set('limit', '500');
      const targetWs = workspace || wsFilter;
      if (targetWs) qs.set('workspace', targetWs);
      if (keyword.trim()) qs.set('q', keyword.trim());
      const resp = await apiFetch<{ logs: AgentConversationItem[] }>(
        `/api/admin/agent-logs?${qs.toString()}`
      );
      setLogs(resp.logs || []);
    } catch (e: unknown) {
      message.error(`加载远端对话日志失败：${e instanceof Error ? e.message : '未知错误'}`);
    } finally {
      setLoading(false);
    }
  }, [workspace, wsFilter, keyword]);

  useEffect(() => {
    void loadLogs();
  }, [loadLogs]);

  const workspaceOptions = useMemo(() => {
    const set = new Set<string>(allWorkspaces);
    for (const item of logs) {
      if (item.workspace) set.add(item.workspace);
    }
    return Array.from(set).sort();
  }, [allWorkspaces, logs]);

  const allTurns = useMemo(() => {
    const filteredLogs =
      dirFilter !== 'all' ? logs.filter((l) => l.direction === dirFilter) : logs;
    const turns: TurnGroup[] = [];
    const bySession = new Map<string, TurnGroup>();

    for (const item of filteredLogs) {
      const sessKey = item.session_key?.trim()
        ? `${item.workspace}::${item.session_key.trim()}`
        : '';
      if (sessKey && bySession.has(sessKey)) {
        bySession.get(sessKey)!.entries.push(item);
      } else {
        const g: TurnGroup = {
          key: sessKey || `single-${item.id}`,
          timestamp: item.timestamp,
          workspace: item.workspace,
          source_agent: item.source_agent || item.token_name || '远端 Agent',
          session_key: item.session_key || '',
          entries: [item],
        };
        turns.push(g);
        if (sessKey) bySession.set(sessKey, g);
      }
    }

    for (const t of turns) {
      t.entries.sort((a, b) => a.id - b.id);
    }
    return turns;
  }, [logs, dirFilter]);

  const totalPages = Math.max(1, Math.ceil(allTurns.length / pageSize));
  const safePage = Math.min(page, totalPages);

  useEffect(() => {
    if (page > totalPages) setPage(totalPages);
  }, [page, totalPages]);

  const dayGroups = useMemo(() => {
    const start = (safePage - 1) * pageSize;
    const pagedTurns = allTurns.slice(start, start + pageSize);
    const byDay: Array<{ day: string; turns: TurnGroup[] }> = [];
    const dayMap = new Map<string, TurnGroup[]>();
    for (const t of pagedTurns) {
      const day = formatTimelineDay(t.timestamp);
      if (!dayMap.has(day)) {
        const arr: TurnGroup[] = [];
        dayMap.set(day, arr);
        byDay.push({ day, turns: arr });
      }
      dayMap.get(day)!.push(t);
    }
    return byDay;
  }, [allTurns, safePage, pageSize]);

  const hasActiveFilters =
    Boolean(keywordInput.trim()) ||
    Boolean(!workspace && wsFilter) ||
    dirFilter !== 'all';

  const handleResetFilters = () => {
    setKeywordInput('');
    setKeyword('');
    if (!workspace) setWsFilter('');
    setDirFilter('all');
    setPage(1);
  };

  const handleDelete = async (id: number) => {
    try {
      await apiFetch(`/api/admin/agent-logs/${id}`, { method: 'DELETE' });
      message.success('已删除该条对话归档');
      await loadLogs();
    } catch (e: unknown) {
      message.error(`删除失败：${e instanceof Error ? e.message : '未知错误'}`);
    }
  };

  const renderDirectionChip = (dir: string) => {
    if (dir === 'user_input') {
      return (
        <StatusChip tone="accent" icon={<UserOutlined />}>
          用户需求
        </StatusChip>
      );
    }
    if (dir === 'agent_output') {
      return (
        <StatusChip tone="neutral" icon={<RobotOutlined />}>
          AI 回复
        </StatusChip>
      );
    }
    return (
      <StatusChip tone="neutral" icon={<MessageOutlined />}>
        纪要
      </StatusChip>
    );
  };

  return (
    <div className="mb-stack-16">
      <FilterBar
        searchValue={keywordInput}
        searchPlaceholder="搜索需求内容、AI 回复或来源…"
        onSearchChange={setKeywordInput}
        chips={[
          { key: 'all', label: '全部' },
          { key: 'user_input', label: '用户需求' },
          { key: 'agent_output', label: 'AI 回复' },
          { key: 'note', label: '纪要' },
        ]}
        activeChip={dirFilter}
        onChipChange={(k) => {
          setDirFilter(k as 'all' | 'user_input' | 'agent_output' | 'note');
          setPage(1);
        }}
        filters={
          !workspace && workspaceOptions.length > 0 ? (
            <Select
              showSearch
              optionFilterProp="label"
              popupMatchSelectWidth={false}
              allowClear
              className={styles.filterSelect}
              placeholder="全部项目"
              value={wsFilter || undefined}
              onChange={(v) => {
                setWsFilter(v || '');
                setPage(1);
              }}
              options={workspaceOptions.map((w) => ({ value: w, label: w }))}
            />
          ) : undefined
        }
        hasActiveFilter={hasActiveFilters}
        onClear={handleResetFilters}
        resultCount={allTurns.length}
        resultUnit="轮对话"
        extra={
          <Button
            size="small"
            icon={<ReloadOutlined />}
            loading={loading}
            onClick={() => void loadLogs()}
          >
            刷新
          </Button>
        }
      />

      <div className="mb-surface">
        {loading && logs.length === 0 ? (
          <ListSkeleton rows={5} />
        ) : dayGroups.length === 0 ? (
          <EmptyState
            title={hasActiveFilters ? '当前筛选条件下没有匹配的对话' : '暂无远端对话归档记录'}
            description={
              hasActiveFilters
                ? '试试清空关键词或切换项目筛选。'
                : '当远端 AI 调用 agent_log 时，用户输入与最终回复会自动归档到本机时间线。'
            }
            action={
              hasActiveFilters ? <Button onClick={handleResetFilters}>清空筛选</Button> : undefined
            }
          />
        ) : (
          <div>
            {dayGroups.map((group) => (
              <StickyDayGroup key={group.day} day={group.day}>
                {group.turns.map((turn) => {
                  const firstSummary = turn.entries[0]?.summary || '对话归档';
                  const isTurnOpen = expandedTurns[turn.key] ?? true;
                  return (
                    <ListRow
                      key={turn.key}
                      icon={<MessageOutlined />}
                      tone="accent"
                      time={formatTimelineHM(turn.timestamp)}
                      sentence={
                        <span className="mb-row-wrap">
                          <span className="mb-fw-600">{turn.source_agent}</span>
                          {!workspace && turn.workspace && (
                            <StatusChip tone="neutral">{turn.workspace}</StatusChip>
                          )}
                          <span className="mb-muted">{firstSummary}</span>
                          {turn.session_key && (
                            <span className="mb-mono mb-text-xs mb-tertiary">
                              #{turn.session_key}
                            </span>
                          )}
                        </span>
                      }
                      actions={
                        <>
                          <RelativeTime value={turn.timestamp} />
                          <Button
                            size="small"
                            type="text"
                            icon={isTurnOpen ? <UpOutlined /> : <DownOutlined />}
                            onClick={() =>
                              setExpandedTurns((prev) => ({
                                ...prev,
                                [turn.key]: !(prev[turn.key] ?? true),
                              }))
                            }
                          >
                            {isTurnOpen ? '收起' : `展开 (${turn.entries.length})`}
                          </Button>
                        </>
                      }
                    >
                      {isTurnOpen && (
                        <div className={styles.expandedBox}>
                          {turn.entries.map((entry) => {
                            const isLong =
                              entry.content.length > 260 || entry.content.split('\n').length > 5;
                            const expanded = Boolean(expandedIds[entry.id]);
                            const displayContent =
                              !isLong || expanded
                                ? entry.content
                                : `${entry.content.slice(0, 260)}\n…`;
                            return (
                              <div key={entry.id} className="mb-subtle-box mb-stack-8">
                                <div className="mb-row-between">
                                  <div className="mb-row-wrap">
                                    {renderDirectionChip(entry.direction)}
                                    <span className="mb-text-sm mb-fw-500">{entry.summary}</span>
                                  </div>
                                  <div className="mb-row">
                                    <Tooltip title="复制完整原文">
                                      <Button
                                        size="small"
                                        type="text"
                                        icon={<CopyOutlined />}
                                        onClick={() => {
                                          void navigator.clipboard?.writeText(entry.content);
                                          message.success('已复制完整内容');
                                        }}
                                      />
                                    </Tooltip>
                                    {isLong && (
                                      <Button
                                        size="small"
                                        type="text"
                                        icon={expanded ? <UpOutlined /> : <DownOutlined />}
                                        onClick={() =>
                                          setExpandedIds((prev) => ({
                                            ...prev,
                                            [entry.id]: !prev[entry.id],
                                          }))
                                        }
                                      >
                                        {expanded ? '收起' : '展开'}
                                      </Button>
                                    )}
                                    <Popconfirm
                                      title="删除这条远端对话归档？"
                                      okText="删除"
                                      cancelText="取消"
                                      okButtonProps={{ danger: true }}
                                      onConfirm={() => void handleDelete(entry.id)}
                                    >
                                      <Button
                                        size="small"
                                        type="text"
                                        danger
                                        icon={<DeleteOutlined />}
                                      />
                                    </Popconfirm>
                                  </div>
                                </div>
                                <div className={styles.convContent}>{displayContent}</div>
                              </div>
                            );
                          })}
                        </div>
                      )}
                    </ListRow>
                  );
                })}
              </StickyDayGroup>
            ))}
          </div>
        )}

        {allTurns.length > pageSize && (
          <div className={styles.paginationBar}>
            <Pagination
              current={safePage}
              pageSize={pageSize}
              total={allTurns.length}
              pageSizeOptions={['10', '20', '50']}
              showSizeChanger
              showTotal={(total, range) => `第 ${range[0]}-${range[1]} 轮 / 共 ${total} 轮`}
              onChange={(nextPage, nextSize) => {
                if (nextSize !== pageSize) {
                  setPageSize(nextSize);
                  setPage(1);
                } else {
                  setPage(nextPage);
                }
              }}
            />
          </div>
        )}
      </div>
    </div>
  );
}
