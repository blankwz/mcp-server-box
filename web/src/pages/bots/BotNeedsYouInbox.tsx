import { Button, Input, Popconfirm, Tag } from 'antd';
import { RelativeTime, StatusChip } from '../../components/ui';
import styles from './BotChatroomWorkspace.module.css';

export interface PendingQuestionItem {
  id: string;
  workspace: string;
  task_id: string;
  source_agent: string;
  question: string;
  options: string[];
  status: string;
  created_at: string;
}

interface Props {
  questions: PendingQuestionItem[];
  replies: Record<string, string>;
  answeringQId: string | null;
  onChangeReply: (qId: string, val: string) => void;
  onAnswer: (qId: string, answerText: string) => void;
  onCancel: (qId: string) => void;
}

export function BotNeedsYouInbox({
  questions,
  replies,
  answeringQId,
  onChangeReply,
  onAnswer,
  onCancel,
}: Props) {
  if (questions.length === 0) return null;

  return (
    <div className={styles.needsYouBar}>
      <div className={styles.needsYouTitleRow}>
        <StatusChip tone="warning" dot>
          待你拍板 ({questions.length})
        </StatusChip>
        <span className="mb-text-xs mb-muted">
          Bot 遇到需要你确认的决策，点选即可秒回
        </span>
      </div>
      {questions.map((q) => (
        <div key={q.id} className={styles.needsYouCard}>
          <div className={styles.needsYouHeader}>
            <div className="mb-row" style={{ gap: 6 }}>
              <span className={styles.monoId}>{q.id}</span>
              {q.workspace && <Tag style={{ marginInlineEnd: 0 }}>{q.workspace}</Tag>}
              {q.task_id && (
                <Tag className="mb-mono" style={{ marginInlineEnd: 0 }}>
                  {q.task_id}
                </Tag>
              )}
              <span className="mb-text-xs mb-muted">
                {q.source_agent || 'Bot'} · <RelativeTime value={q.created_at} />
              </span>
            </div>
            <Popconfirm
              title={`忽略提问 ${q.id}？`}
              okText="忽略"
              cancelText="取消"
              onConfirm={() => onCancel(q.id)}
            >
              <Button size="small" type="text" danger loading={answeringQId === q.id}>
                忽略
              </Button>
            </Popconfirm>
          </div>
          <div className={styles.needsYouQuestion}>{q.question}</div>
          {q.options && q.options.length > 0 && (
            <div className={styles.needsYouOptions}>
              {q.options.map((opt) => (
                <Button
                  key={opt}
                  size="small"
                  type="primary"
                  ghost
                  loading={answeringQId === q.id}
                  onClick={() => onAnswer(q.id, opt)}
                >
                  {opt}
                </Button>
              ))}
            </div>
          )}
          <div className={styles.needsYouCustomRow}>
            <Input
              size="small"
              value={replies[q.id] || ''}
              onChange={(e) => onChangeReply(q.id, e.target.value)}
              placeholder="或输入自定义回复后回车..."
              onPressEnter={() => onAnswer(q.id, replies[q.id] || '')}
            />
            <Button
              size="small"
              type="primary"
              loading={answeringQId === q.id}
              onClick={() => onAnswer(q.id, replies[q.id] || '')}
            >
              回复
            </Button>
          </div>
        </div>
      ))}
    </div>
  );
}
