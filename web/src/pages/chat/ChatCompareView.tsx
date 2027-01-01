import { useEffect, useState } from 'react';
import { ThoughtChain } from '@ant-design/x';
import { Alert, Button, Card, Empty, Space, Spin, Tag, Tooltip, message } from 'antd';
import {
  BulbOutlined,
  CheckOutlined,
  CopyOutlined,
  LoadingOutlined,
  RobotOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import { ChatMarkdown } from './ChatMarkdown';
import { fmtTokens } from './chatTypes';
import styles from './chatWorkspace.module.css';

export interface CompareModelRun {
  model: string;
  transportKind?: 'magpie' | 'gemini-sidecar';
  startedAtMs?: number;
  status: 'idle' | 'streaming' | 'done' | 'error';
  content: string;
  reasoning: string;
  error?: string;
  sessionKey?: string;
  threadId?: string;
  usage?: {
    all_tokens?: number;
    hit_rate?: number | null;
    cost_usd?: number;
    duration_ms?: number;
  };
}

export interface ChatCompareViewProps {
  prompt: string;
  runs: CompareModelRun[];
  onAdoptRun: (run: CompareModelRun) => void;
}

export function ChatCompareView({ prompt, runs, onAdoptRun }: ChatCompareViewProps) {
  const hasRunning = runs.some((r) => r.status === 'streaming');
  const [nowMs, setNowMs] = useState(() => Date.now());

  useEffect(() => {
    if (!hasRunning) return;
    const timer = window.setInterval(() => setNowMs(Date.now()), 500);
    return () => window.clearInterval(timer);
  }, [hasRunning]);

  if (runs.length === 0) {
    return (
      <div className={styles.messagesStage}>
        <div className={styles.welcomeWrap}>
          <div className={styles.welcomeCard}>
            <Empty
              description="选择 2 至 4 个模型（支持 Magpie 与 Sidecar 混合对比），在下方输入问题，即可并行对比各模型的回答质量、思考链与响应耗时。"
            />
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className={styles.messagesStage}>
      <div className={styles.compareWrap}>
        {prompt && (
          <Card size="small" className={styles.comparePromptCard}>
            <Space size={8}>
              <Tag color="geekblue" className={styles.compactTag}>
                对比提问
              </Tag>
              <span className="mb-text-sm mb-fw-600 mb-text">{prompt}</span>
            </Space>
          </Card>
        )}

        <div className={styles.compareGrid}>
          {runs.map((run) => {
            const isStreaming = run.status === 'streaming';
            const isSidecar = run.transportKind === 'gemini-sidecar';
            const elapsedSec =
              isStreaming && run.startedAtMs
                ? Math.max(0.1, (nowMs - run.startedAtMs) / 1000).toFixed(1)
                : null;
            return (
              <Card
                key={`${run.transportKind || 'magpie'}:${run.model}`}
                size="small"
                className={styles.compareCard}
                title={
                  <Space size={6}>
                    <RobotOutlined className="mb-accent" />
                    <Tag color={isSidecar ? 'purple' : 'geekblue'} className={styles.compactTag}>
                      {isSidecar ? 'Sidecar' : 'Magpie'}
                    </Tag>
                    <span className="mb-mono mb-text-xs mb-truncate">{run.model}</span>
                    {isStreaming && <Spin size="small" />}
                  </Space>
                }
                extra={
                  <Space size={4}>
                    {run.content && (
                      <Tooltip title="复制此模型回答">
                        <Button
                          size="small"
                          type="text"
                          icon={<CopyOutlined />}
                          onClick={() => {
                            void navigator.clipboard?.writeText(run.content);
                            message.success(`已复制 ${run.model} 的回答`);
                          }}
                        />
                      </Tooltip>
                    )}
                    {run.status === 'done' && run.content && (
                      <Tooltip title="采纳此回答并切回单模型对话继续深入">
                        <Button
                          size="small"
                          type="primary"
                          ghost
                          icon={<CheckOutlined />}
                          onClick={() => onAdoptRun(run)}
                        >
                          采纳
                        </Button>
                      </Tooltip>
                    )}
                  </Space>
                }
              >
                <div className="mb-stack-8">
                  {run.usage && (
                    <Space size={4} wrap>
                      <Tag icon={<ThunderboltOutlined />} className={styles.compactTag}>
                        {fmtTokens(run.usage.all_tokens)} tok
                      </Tag>
                      {run.usage.hit_rate !== null && run.usage.hit_rate !== undefined && (
                        <Tag color="green" className={styles.compactTag}>
                          命中 {(run.usage.hit_rate * 100).toFixed(0)}%
                        </Tag>
                      )}
                      {run.usage.duration_ms ? (
                        <Tag className={styles.compactTag}>
                          {(run.usage.duration_ms / 1000).toFixed(1)}s
                        </Tag>
                      ) : null}
                      {run.usage.cost_usd ? (
                        <span className="mb-text-xs mb-tertiary">
                          ${run.usage.cost_usd.toFixed(4)}
                        </span>
                      ) : null}
                    </Space>
                  )}

                  {run.reasoning && (
                    <div className={styles.thoughtBox}>
                      <ThoughtChain
                        size="small"
                        collapsible
                        items={[
                          {
                            key: 'reasoning',
                            title: `深度思考（${run.reasoning.length} 字）`,
                            status: isStreaming && !run.content ? 'pending' : 'success',
                            icon:
                              isStreaming && !run.content ? (
                                <LoadingOutlined />
                              ) : (
                                <BulbOutlined />
                              ),
                            content: <pre className={styles.reasoningPre}>{run.reasoning}</pre>,
                          },
                        ]}
                      />
                    </div>
                  )}

                  {run.error && <Alert type="error" showIcon message={run.error} />}

                  {run.content ? (
                    <ChatMarkdown content={run.content} />
                  ) : isStreaming ? (
                    <span className="mb-text-xs mb-muted">
                      {isSidecar
                        ? `Sidecar 生成中${elapsedSec ? ` (${elapsedSec}s)` : ''}...`
                        : '流式生成中...'}
                    </span>
                  ) : null}
                </div>
              </Card>
            );
          })}
        </div>
      </div>
    </div>
  );
}
