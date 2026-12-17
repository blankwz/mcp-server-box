import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Button,
  Empty,
  Input,
  Pagination,
  Popconfirm,
  Select,
  Skeleton,
  Space,
  Tag,
  Tooltip,
  Typography,
  message,
} from 'antd';
import {
  CloseCircleOutlined,
  CopyOutlined,
  DeleteOutlined,
  DownOutlined,
  MessageOutlined,
  ReloadOutlined,
  RobotOutlined,
  SearchOutlined,
  UpOutlined,
  UserOutlined,
} from '@ant-design/icons';
import { WorkspaceItem, apiFetch } from '../../api';
import { RelativeTime } from '../../components/ui';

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
  /** If set, locks the timeline to a single project workspace (used inside FolderDetailDrawer). */
  workspace?: string;
}

function formatDayLabel(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '更早';
  const now = new Date();
  const todayStr = now.toDateString();
  const yest = new Date(now);
  yest.setDate(yest.getDate() - 1);
  if (d.toDateString() === todayStr) return '今天';
  if (d.toDateString() === yest.toDateString()) return '昨天';
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(
    d.getDate()
  ).padStart(2, '0')}`;
}

function formatTimeHM(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '';
  return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
}

export const AgentLogsTimeline: React.FC<AgentLogsTimelineProps> = ({ workspace }) => {
  const [logs, setLogs] = useState<AgentConversationItem[]>([]);
  const [allWorkspaces, setAllWorkspaces] = useState<string[]>([]);
  const [loading, setLoading] = useState(true);
  const [keywordInput, setKeywordInput] = useState('');
  const [keyword, setKeyword] = useState('');
  const [wsFilter, setWsFilter] = useState<string>(workspace || '');
  const [dirFilter, setDirFilter] = useState<string>('');
  const [page, setPage] = useState<number>(1);
  const [pageSize, setPageSize] = useState<number>(10);
  const [expandedIds, setExpandedIds] = useState<Record<number, boolean>>({});

  // Debounce keyword search (300ms)
  useEffect(() => {
    const timer = window.setTimeout(() => {
      setKeyword(keywordInput.trim());
      setPage(1);
    }, 300);
    return () => window.clearTimeout(timer);
  }, [keywordInput]);

  // Fetch full workspace list once so dropdown never shrinks when filtered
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
    } catch (e: any) {
      message.error(`加载远端对话日志失败：${e.message}`);
    } finally {
      setLoading(false);
    }
  }, [workspace, wsFilter, keyword]);

  useEffect(() => {
    loadLogs();
  }, [loadLogs]);

  const workspaceOptions = useMemo(() => {
    const set = new Set<string>(allWorkspaces);
    for (const item of logs) {
      if (item.workspace) set.add(item.workspace);
    }
    return Array.from(set).sort();
  }, [allWorkspaces, logs]);

  // Group paired user_input + agent_output by session_key while preserving newest-first timeline order
  const allTurns = useMemo(() => {
    const filteredLogs = dirFilter
      ? logs.filter((l) => l.direction === dirFilter)
      : logs;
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

    // Within each turn, sort chronologically (user_input first, then notes, then agent_output)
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
      const day = formatDayLabel(t.timestamp);
      if (!dayMap.has(day)) {
        const arr: TurnGroup[] = [];
        dayMap.set(day, arr);
        byDay.push({ day, turns: arr });
      }
      dayMap.get(day)!.push(t);
    }
    return byDay;
  }, [allTurns, safePage, pageSize]);

  const hasActiveFilters = Boolean(keyword) || Boolean(!workspace && wsFilter) || Boolean(dirFilter);

  const handleResetFilters = () => {
    setKeywordInput('');
    setKeyword('');
    if (!workspace) setWsFilter('');
    setDirFilter('');
    setPage(1);
  };

  const toggleExpand = (id: number) => {
    setExpandedIds((prev) => ({ ...prev, [id]: !prev[id] }));
  };

  const handleDelete = async (id: number) => {
    try {
      await apiFetch(`/api/admin/agent-logs/${id}`, { method: 'DELETE' });
      message.success('已删除该条对话归档');
      loadLogs();
    } catch (e: any) {
      message.error(`删除失败：${e.message}`);
    }
  };

  const renderDirectionTag = (dir: string) => {
    if (dir === 'user_input') {
      return (
        <Tag color="blue" icon={<UserOutlined />} style={{ margin: 0, fontSize: 11 }}>
          用户需求
        </Tag>
      );
    }
    if (dir === 'agent_output') {
      return (
        <Tag color="default" icon={<RobotOutlined />} style={{ margin: 0, fontSize: 11 }}>
          AI 回复
        </Tag>
      );
    }
    return (
      <Tag color="default" icon={<MessageOutlined />} style={{ margin: 0, fontSize: 11 }}>
        纪要
      </Tag>
    );
  };

  return (
    <Space direction="vertical" size={14} style={{ width: '100%' }}>
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 10,
          flexWrap: 'wrap',
        }}
      >
        <Space size={8} wrap style={{ flex: 1, minWidth: 200 }}>
          <Input
            allowClear
            prefix={<SearchOutlined style={{ color: 'var(--text-tertiary)' }} />}
            placeholder="搜索需求内容、AI 回复或来源..."
            value={keywordInput}
            onChange={(e) => setKeywordInput(e.target.value)}
            onPressEnter={() => {
              setKeyword(keywordInput.trim());
              setPage(1);
            }}
            style={{ width: 260, maxWidth: '100%', borderRadius: 9999 }}
          />
          {!workspace && workspaceOptions.length > 0 && (
            <Select
              showSearch
              allowClear
              placeholder="全部项目"
              value={wsFilter || undefined}
              onChange={(v) => {
                setWsFilter(v || '');
                setPage(1);
              }}
              style={{ width: 160 }}
              options={workspaceOptions.map((w) => ({ value: w, label: w }))}
            />
          )}
          <Select
            allowClear
            placeholder="全部类型"
            value={dirFilter || undefined}
            onChange={(v) => {
              setDirFilter(v || '');
              setPage(1);
            }}
            style={{ width: 120 }}
            options={[
              { value: 'user_input', label: '用户需求' },
              { value: 'agent_output', label: 'AI 回复' },
              { value: 'note', label: '纪要' },
            ]}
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

        <Space size={8}>
          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
            共 {allTurns.length} 轮对话（{logs.length} 条归档）
          </Typography.Text>
          <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={loadLogs}>
            刷新
          </Button>
        </Space>
      </div>

      {loading && logs.length === 0 ? (
        <Skeleton active paragraph={{ rows: 5 }} />
      ) : dayGroups.length === 0 ? (
        <Empty
          image={Empty.PRESENTED_IMAGE_SIMPLE}
          description={
            hasActiveFilters ? (
              <Space direction="vertical" size={4}>
                <span className="text-13 fw-600 text-primary">当前筛选条件下没有匹配的对话</span>
                <span className="text-12 text-secondary">试试清空关键词或切换项目筛选。</span>
              </Space>
            ) : (
              <Space direction="vertical" size={4}>
                <span className="text-13 fw-600 text-primary">暂无「远端对话」归档记录</span>
                <span className="text-12 text-secondary">
                  当 Gemini / Claude / Cursor 等远端 Agent 收到直接需求时，会自动通过{' '}
                  <code>agent_log</code> 将完整用户输入与最终回复永久归档到本机时间线。
                </span>
              </Space>
            )
          }
        >
          {hasActiveFilters && <Button onClick={handleResetFilters}>重置筛选</Button>}
        </Empty>
      ) : (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
          {dayGroups.map((group) => (
            <div key={group.day}>
              <div className="timeline-day-header" style={{ marginBottom: 10 }}>
                {group.day}
              </div>

              <div
                style={{
                  position: 'relative',
                  paddingLeft: 18,
                  borderLeft: '2px solid var(--border-secondary)',
                  marginLeft: 6,
                  display: 'flex',
                  flexDirection: 'column',
                  gap: 14,
                }}
              >
                {group.turns.map((turn) => (
                  <div
                    key={turn.key}
                    style={{
                      position: 'relative',
                      background: 'var(--bg-container)',
                      border: '1px solid var(--border-secondary)',
                      borderRadius: 10,
                      padding: '12px 14px',
                      display: 'flex',
                      flexDirection: 'column',
                      gap: 10,
                    }}
                  >
                    {/* Timeline dot */}
                    <span
                      style={{
                        position: 'absolute',
                        left: -25,
                        top: 16,
                        width: 10,
                        height: 10,
                        borderRadius: '50%',
                        background: 'var(--color-primary)',
                        border: '2px solid var(--bg-layout)',
                      }}
                    />

                    {/* Turn Header */}
                    <div
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        gap: 8,
                        flexWrap: 'wrap',
                      }}
                    >
                      <Space size={6} wrap>
                        <Tag color="geekblue" style={{ margin: 0, fontSize: 11 }}>
                          {turn.source_agent}
                        </Tag>
                        {!workspace && turn.workspace && (
                          <Tag style={{ margin: 0, fontSize: 11 }}>{turn.workspace}</Tag>
                        )}
                        {turn.session_key && (
                          <span className="font-mono text-12 text-tertiary">
                            #{turn.session_key}
                          </span>
                        )}
                      </Space>
                      <Space size={6} className="text-12 text-tertiary">
                        <span>{formatTimeHM(turn.timestamp)}</span>
                        <span>·</span>
                        <RelativeTime value={turn.timestamp} />
                      </Space>
                    </div>

                    {/* Paired entries inside this turn */}
                    <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                      {turn.entries.map((entry) => {
                        const isLong = entry.content.length > 260 || entry.content.split('\n').length > 5;
                        const expanded = Boolean(expandedIds[entry.id]);
                        const displayContent =
                          !isLong || expanded
                            ? entry.content
                            : entry.content.slice(0, 260) + '\n...';
                        return (
                          <div
                            key={entry.id}
                            style={{
                              background: 'var(--bg-subtle)',
                              border: '1px solid var(--border-secondary)',
                              borderRadius: 8,
                              padding: '9px 12px',
                              display: 'flex',
                              flexDirection: 'column',
                              gap: 6,
                            }}
                          >
                            <div
                              style={{
                                display: 'flex',
                                alignItems: 'center',
                                justifyContent: 'space-between',
                                gap: 8,
                                flexWrap: 'wrap',
                              }}
                            >
                              <Space size={6} wrap>
                                {renderDirectionTag(entry.direction)}
                                <span className="text-13 fw-500 text-primary">
                                  {entry.summary}
                                </span>
                              </Space>
                              <Space size={2}>
                                <Tooltip title="复制完整原文">
                                  <Button
                                    size="small"
                                    type="text"
                                    icon={<CopyOutlined />}
                                    onClick={() => {
                                      navigator.clipboard?.writeText(entry.content);
                                      message.success('已复制完整内容');
                                    }}
                                  />
                                </Tooltip>
                                {isLong && (
                                  <Button
                                    size="small"
                                    type="text"
                                    icon={expanded ? <UpOutlined /> : <DownOutlined />}
                                    onClick={() => toggleExpand(entry.id)}
                                  >
                                    {expanded ? '收起' : '展开'}
                                  </Button>
                                )}
                                <Popconfirm
                                  title="删除这条远端对话归档？"
                                  okText="删除"
                                  cancelText="取消"
                                  okButtonProps={{ danger: true }}
                                  onConfirm={() => handleDelete(entry.id)}
                                >
                                  <Button size="small" type="text" danger icon={<DeleteOutlined />} />
                                </Popconfirm>
                              </Space>
                            </div>

                            <div
                              style={{
                                whiteSpace: 'pre-wrap',
                                wordBreak: 'break-word',
                                fontSize: 12.5,
                                lineHeight: 1.6,
                                color: 'var(--text-secondary)',
                              }}
                            >
                              {displayContent}
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  </div>
                ))}
              </div>
            </div>
          ))}
        </div>
      )}

      {allTurns.length > pageSize && (
        <div className="audit-pagination-bar">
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
    </Space>
  );
};
