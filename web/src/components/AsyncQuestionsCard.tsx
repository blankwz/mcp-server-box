import React, { useCallback, useEffect, useState } from 'react';
import { Button, Card, Input, Popconfirm, Space, Tag, Typography, message } from 'antd';
import { CheckOutlined, CloseOutlined, QuestionCircleOutlined, ReloadOutlined } from '@ant-design/icons';
import { AsyncQuestionItem, apiFetch } from '../api';

export const AsyncQuestionsCard: React.FC = () => {
  const [items, setItems] = useState<AsyncQuestionItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [submitting, setSubmitting] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const res = await apiFetch<{ items: AsyncQuestionItem[] }>('/api/admin/questions?status=pending&limit=20');
      setItems(res.items || []);
    } catch {
      // ignore transient errors
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  const submitAnswer = async (id: string, answer: string) => {
    const trimmed = answer.trim();
    if (!trimmed) {
      message.warning('请输入答复内容');
      return;
    }
    setSubmitting(id);
    try {
      await apiFetch(`/api/admin/questions/${encodeURIComponent(id)}/answer`, {
        method: 'POST',
        body: JSON.stringify({ answer: trimmed }),
      });
      message.success(`已答复 ${id}`);
      setDrafts((prev) => {
        const next = { ...prev };
        delete next[id];
        return next;
      });
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '提交答复失败');
    } finally {
      setSubmitting(null);
    }
  };

  const cancelQuestion = async (id: string) => {
    setSubmitting(id);
    try {
      await apiFetch(`/api/admin/questions/${encodeURIComponent(id)}/cancel`, { method: 'POST' });
      message.success(`已取消 ${id}`);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '取消失败');
    } finally {
      setSubmitting(null);
    }
  };

  if (items.length === 0) {
    return null;
  }

  return (
    <Card
      size="small"
      title={
        <Space size={8}>
          <QuestionCircleOutlined style={{ color: '#fa8c16' }} />
          <span>待答复的 AI 异步提问（{items.length}）</span>
        </Space>
      }
      extra={
        <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={load}>
          刷新
        </Button>
      }
    >
      <Space direction="vertical" style={{ width: '100%' }} size={12}>
        {items.map((q) => (
          <div
            key={q.id}
            style={{
              padding: '10px 12px',
              borderRadius: 8,
              border: '1px solid var(--border-secondary)',
            }}
          >
            <Space direction="vertical" style={{ width: '100%' }} size={8}>
              <Space wrap size={6}>
                <Tag color="orange">{q.id}</Tag>
                {q.workspace && <Tag>{q.workspace}</Tag>}
                {q.task_id && <Tag color="blue">{q.task_id}</Tag>}
                {q.source_agent && (
                  <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                    来自 {q.source_agent}
                  </Typography.Text>
                )}
              </Space>

              <Typography.Paragraph style={{ marginBottom: 0, whiteSpace: 'pre-wrap' }}>
                {q.question}
              </Typography.Paragraph>

              {q.options && q.options.length > 0 && (
                <Space wrap size={6}>
                  {q.options.map((opt, idx) => (
                    <Button
                      key={idx}
                      size="small"
                      loading={submitting === q.id}
                      onClick={() => submitAnswer(q.id, opt)}
                    >
                      {idx + 1}. {opt}
                    </Button>
                  ))}
                </Space>
              )}

              <Space.Compact style={{ width: '100%' }}>
                <Input
                  size="small"
                  value={drafts[q.id] ?? ''}
                  onChange={(e) => setDrafts((prev) => ({ ...prev, [q.id]: e.target.value }))}
                  placeholder="输入自定义答复并提交..."
                  onPressEnter={() => submitAnswer(q.id, drafts[q.id] ?? '')}
                />
                <Button
                  size="small"
                  type="primary"
                  icon={<CheckOutlined />}
                  loading={submitting === q.id}
                  onClick={() => submitAnswer(q.id, drafts[q.id] ?? '')}
                >
                  答复
                </Button>
                <Popconfirm
                  title="确认取消该异步提问？"
                  okText="取消提问"
                  cancelText="返回"
                  onConfirm={() => cancelQuestion(q.id)}
                >
                  <Button size="small" danger icon={<CloseOutlined />} loading={submitting === q.id}>
                    取消
                  </Button>
                </Popconfirm>
              </Space.Compact>
            </Space>
          </div>
        ))}
      </Space>
    </Card>
  );
};
