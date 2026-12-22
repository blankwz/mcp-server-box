import { Button, Collapse } from 'antd';
import { AuditRecord } from '../../api';
import { RelativeTime, StatusDot } from '../../components/ui';
import { useNavigation } from '../../utils/navigation';
import { TOOL_VERB_MAP, extractTargetFromArgs } from '../../utils/terminology';
import styles from './tokens.module.css';

export interface RecentActivitySectionProps {
  connName: string;
  records: AuditRecord[];
  onClose: () => void;
}

export function RecentActivitySection({
  connName,
  records,
  onClose,
}: RecentActivitySectionProps) {
  const { navigate } = useNavigation();

  return (
    <Collapse
      size="small"
      items={[
        {
          key: 'recent',
          label: `最近活动（${records.length} 条）`,
          extra: (
            <Button
              type="link"
              size="small"
              onClick={(e) => {
                e.stopPropagation();
                onClose();
                navigate('activity', { conn: connName });
              }}
            >
              在活动记录里查看全部 →
            </Button>
          ),
          children:
            records.length === 0 ? (
              <div className="mb-subtle-box mb-text-xs mb-muted">
                这个连接还没有调用记录。在 AI 所在电脑完成接入后，操作会显示在这里。
              </div>
            ) : (
              <div className={styles.activityList}>
                {records.map((rec) => {
                  const verb = TOOL_VERB_MAP[rec.tool_name]?.verb || rec.tool_name;
                  const target = extractTargetFromArgs(rec.args_summary);
                  return (
                    <div key={rec.id} className={styles.activityRow}>
                      <div className="mb-row-wrap">
                        <StatusDot
                          status={
                            rec.status === 'ok'
                              ? 'ok'
                              : rec.status === 'blocked'
                                ? 'error'
                                : 'warn'
                          }
                        />
                        <span className="mb-text-xs">
                          {verb} {rec.workspace ? `${rec.workspace}` : ''}
                          {target ? (rec.workspace ? ` / ${target}` : ` ${target}`) : ''}
                        </span>
                      </div>
                      <RelativeTime value={rec.timestamp} />
                    </div>
                  );
                })}
              </div>
            ),
        },
      ]}
    />
  );
}
