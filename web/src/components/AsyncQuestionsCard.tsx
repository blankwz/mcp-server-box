import { useCallback, useEffect, useState } from 'react';
import { Button, Input, Popconfirm, Space, message } from 'antd';
import { CheckOutlined, CloseOutlined, QuestionCircleOutlined, ReloadOutlined } from '@ant-design/icons';
import { AsyncQuestionItem, apiFetch } from '../api';
import { Section, StatusChip } from './ui';

export function AsyncQuestionsCard() {
  const [items, setItems] = useState<AsyncQuestionItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [submitting, setSubmitting] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const res = await apiFetch<{ items: AsyncQuestionItem[] }>(
        '/api/admin/questions?status=pending&limit=20'
      );
      setItems(res.items || []);
    } catch {
      // ignore transient errors
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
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

  if (items.length === 0) return null;

  return (
    <Section
      title={
        <span className="mb-row">
          <QuestionCircleOutlined className="mb-warning" />
          <span>待答复的 AI 提问（{items.length}）</span>
        </span>
      }
      actions={
        <Button
          size="small"
          type="text"
          icon={<ReloadOutlined />}
          aria-label="刷新待答复提问"
          loading={loading}
          onClick={() => void load()}
        />
      }
    >
      <div className="mb-stack-8">
        {items.map((q) => (
          <div key={q.id} className="mb-subtle-box mb-stack-8">
            <div className="mb-row-wrap">
              <StatusChip tone="warning">{q.id}</StatusChip>
              {q.workspace && <StatusChip tone="neutral">{q.workspace}</StatusChip>}
              {q.source_agent && <span className="mb-text-xs mb-muted">来自 {q.source_agent}</span>}
            </div>

            <div className="mb-text-sm">{q.question}</div>

            {q.options && q.options.length > 0 && (
              <div className="mb-row-wrap">
                {q.options.map((opt, idx) => (
                  <Button
                    key={idx}
                    size="small"
                    loading={submitting === q.id}
                    onClick={() => void submitAnswer(q.id, opt)}
                  >
                    {idx + 1}. {opt}
                  </Button>
                ))}
              </div>
            )}

            <Space.Compact>
              <Input
                value={drafts[q.id] ?? ''}
                onChange={(e) => setDrafts((prev) => ({ ...prev, [q.id]: e.target.value }))}
                placeholder="输入答复内容…"
                onPressEnter={() => void submitAnswer(q.id, drafts[q.id] ?? '')}
              />
              <Button
                icon={<CheckOutlined />}
                loading={submitting === q.id}
                onClick={() => void submitAnswer(q.id, drafts[q.id] ?? '')}
              >
                答复
              </Button>
              <Popconfirm
                title="确认取消该提问？"
                okText="取消提问"
                cancelText="返回"
                onConfirm={() => void cancelQuestion(q.id)}
              >
                <Button danger icon={<CloseOutlined />} loading={submitting === q.id}>
                  取消
                </Button>
              </Popconfirm>
            </Space.Compact>
          </div>
        ))}
      </div>
    </Section>
  );
}
