import React from 'react';
import { Button, Card, Collapse, Descriptions, Drawer, Empty, Space, Table, Tag, Tooltip, Typography, message } from 'antd';
import type { ColumnsType } from 'antd/es/table';
import { CopyText, RelativeTime } from '../../components/ui';
import styles from '../devPages.module.css';

export interface SessionDetailTotals {
  calls: number;
  all_tokens: number;
  hit_rate: number | null;
  cache_covered_calls: number;
  cost_usd: number;
}

export interface SessionDetailData<TCall = unknown> {
  summary: {
    session_key: string;
    title: string;
    workspace: string;
    totals: SessionDetailTotals;
    est_mcp_tokens: number;
    mcp_tool_calls: number;
    mcp_tool_duration_ms: number;
    mcp_payload_bytes: number;
  };
  threads: Array<{
    id: string;
    role: string;
    model: string;
    turn_count: number;
    magpie_session: string;
    messages_json: string;
  }>;
  calls: TCall[];
  conversations: Array<{
    id: number;
    timestamp: string;
    direction: string;
    summary: string;
    content: string;
  }>;
}

export interface SessionDetailDrawerProps<TCall> {
  open: boolean;
  loading: boolean;
  detail: SessionDetailData<TCall> | null;
  onClose: () => void;
  requestColumns: ColumnsType<TCall>;
  fmtTokens: (n: number) => string;
  fmtCost: (n: number) => string;
  fmtHitRate: (r: number | null) => string;
  hitRateColor: (r: number | null) => string | undefined;
  fmtDurationMs: (ms: number) => string;
  fmtBytes: (b: number) => string;
  renderTokenBreakdownTooltip: (totals: any) => React.ReactNode;
}

export function SessionDetailDrawer<TCall extends { id: number | string }>({
  open,
  loading,
  detail,
  onClose,
  requestColumns,
  fmtTokens,
  fmtCost,
  fmtHitRate,
  hitRateColor,
  fmtDurationMs,
  fmtBytes,
  renderTokenBreakdownTooltip,
}: SessionDetailDrawerProps<TCall>) {
  return (
    <Drawer
      title={detail ? `会话树 · ${detail.summary.title}` : '会话详情'}
      open={open}
      onClose={onClose}
      extra={
        detail ? (
          <Button
            size="small"
            onClick={() => {
              const s = detail.summary;
              const lines = [
                `## MCP 会话摘要 · ${s.title}`,
                `- Session Key: \`${s.session_key}\``,
                `- 项目空间: ${s.workspace || '全局'}`,
                `- 模型调用: ${s.totals.calls} 次 | MCP 工具调用: ${s.mcp_tool_calls} 次`,
                `- 总 Token: ${fmtTokens(s.totals.all_tokens)} | 预估费用: ${fmtCost(s.totals.cost_usd)}`,
              ];
              void navigator.clipboard?.writeText(lines.join('\n'));
              message.success('已复制会话 Markdown 摘要');
            }}
          >
            复制摘要
          </Button>
        ) : undefined
      }
      width={760}
      loading={loading}
    >
      {detail && (
        <div className="mb-stack-16">
          <Descriptions bordered size="small" column={2}>
            <Descriptions.Item label="Session Key">
              <CopyText text={detail.summary.session_key} mono />
            </Descriptions.Item>
            <Descriptions.Item label="项目空间">
              {detail.summary.workspace || '全局'}
            </Descriptions.Item>
            <Descriptions.Item label="总 Token（含缓存）">
              {detail.summary.totals.calls > 0 ? (
                <Tooltip title={renderTokenBreakdownTooltip(detail.summary.totals)}>
                  <Typography.Text strong>
                    {fmtTokens(detail.summary.totals.all_tokens)}
                  </Typography.Text>
                </Tooltip>
              ) : detail.summary.est_mcp_tokens > 0 ? (
                <Space size={4}>
                  <Typography.Text>~{fmtTokens(detail.summary.est_mcp_tokens)}</Typography.Text>
                  <Tag className={styles.m0}>MCP 粗估</Tag>
                </Space>
              ) : (
                '—'
              )}
            </Descriptions.Item>
            <Descriptions.Item label="缓存命中率">
              {detail.summary.totals.hit_rate !== null ? (
                <Tag color={hitRateColor(detail.summary.totals.hit_rate)}>
                  {fmtHitRate(detail.summary.totals.hit_rate)}（覆盖{' '}
                  {detail.summary.totals.cache_covered_calls}/{detail.summary.totals.calls}）
                </Tag>
              ) : (
                '—'
              )}
            </Descriptions.Item>
            <Descriptions.Item label="MCP 工具调用">
              {detail.summary.mcp_tool_calls} 次 · {fmtDurationMs(detail.summary.mcp_tool_duration_ms)}
            </Descriptions.Item>
            <Descriptions.Item label="MCP 传输负载">
              {fmtBytes(detail.summary.mcp_payload_bytes)}
            </Descriptions.Item>
          </Descriptions>

          <Card size="small" title={`Worker 子线程 (${detail.threads.length})`}>
            {detail.threads.length === 0 ? (
              <Empty description="该会话尚未调度过 Magpie Worker 模型" />
            ) : (
              <Collapse
                items={detail.threads.map((th) => {
                  let msgs: Array<{ role: string; content: string }> = [];
                  try {
                    msgs = JSON.parse(th.messages_json || '[]');
                  } catch {
                    msgs = [];
                  }
                  return {
                    key: th.id,
                    label: (
                      <Space wrap size={6}>
                        <Tag color="blue">{th.role}</Tag>
                        <Typography.Text strong>{th.model}</Typography.Text>
                        <Typography.Text code className="mb-text-xs">
                          {th.id}
                        </Typography.Text>
                        <span className="mb-text-xs mb-muted">
                          {th.turn_count} 轮 · {th.magpie_session}
                        </span>
                      </Space>
                    ),
                    children: (
                      <div className="mb-stack-8">
                        {msgs.map((m, idx) => (
                          <Card
                            key={idx}
                            size="small"
                            type="inner"
                            title={
                              <Tag color={m.role === 'assistant' ? 'green' : m.role === 'system' ? 'default' : 'blue'}>
                                {m.role}
                              </Tag>
                            }
                          >
                            <Typography.Paragraph className={`mb-text-xs ${styles.preWrapNoMargin}`}>
                              {m.content}
                            </Typography.Paragraph>
                          </Card>
                        ))}
                      </div>
                    ),
                  };
                })}
              />
            )}
          </Card>

          <Card size="small" title={`模型调用记录 (${detail.calls.length})`}>
            <Table
              rowKey="id"
              size="small"
              pagination={{ pageSize: 10 }}
              dataSource={detail.calls}
              columns={requestColumns.filter((c) =>
                ['timestamp', 'model', 'input_tokens', 'output_tokens', 'cache_read', 'hit_rate', 'duration_ms', 'status'].includes(
                  String(c.key)
                )
              )}
            />
          </Card>

          {detail.conversations.length > 0 && (
            <Card size="small" title={`主 AI 指挥归档 (${detail.conversations.length})`}>
              <div className="mb-stack-8">
                {detail.conversations.map((c) => (
                  <Card
                    key={c.id}
                    size="small"
                    type="inner"
                    title={
                      <Space size={6}>
                        <Tag color={c.direction === 'user_input' ? 'blue' : 'green'}>
                          {c.direction}
                        </Tag>
                        <span>{c.summary}</span>
                      </Space>
                    }
                    extra={<RelativeTime value={c.timestamp} />}
                  >
                    <Typography.Paragraph
                      ellipsis={{ rows: 4, expandable: true, symbol: '展开' }}
                      className={`mb-text-xs ${styles.preWrapNoMargin}`}
                    >
                      {c.content}
                    </Typography.Paragraph>
                  </Card>
                ))}
              </div>
            </Card>
          )}
        </div>
      )}
    </Drawer>
  );
}
