import { Button, Input, Popconfirm, Select, Switch, Tag } from 'antd';
import { DeleteOutlined, ExportOutlined, PlusOutlined } from '@ant-design/icons';
import { isSafeNavigableUrl, type WorkspaceItem } from '../../api';
import { StatusChip } from '../../components/ui';
import styles from '../BotFactoryPage.module.css';
import type { CliWorkerItem, PatrolCardItem } from './botFactoryTypes';

export interface BotPatrolAndWorkersSectionProps {
  quickCardTitle: string;
  onChangeQuickCardTitle: (val: string) => void;
  quickCardWorkspace: string;
  onChangeQuickCardWorkspace: (val: string) => void;
  workspaces: WorkspaceItem[];
  addingCard: boolean;
  onAddQuickCard: () => void;
  cards: PatrolCardItem[];
  onToggleCard: (card: PatrolCardItem, checked: boolean) => void;
  onDeleteCard: (id: string) => void;
  workers: CliWorkerItem[];
  showWorkers?: boolean;
}

export function BotPatrolAndWorkersSection({
  quickCardTitle,
  onChangeQuickCardTitle,
  quickCardWorkspace,
  onChangeQuickCardWorkspace,
  workspaces,
  addingCard,
  onAddQuickCard,
  cards,
  onToggleCard,
  onDeleteCard,
  workers,
  showWorkers = true,
}: BotPatrolAndWorkersSectionProps) {
  return (
    <>
      <div className="mb-stack-8">
        <div className={styles.iosTitle}>临时多盯一件事</div>
        <div className={styles.iosDesc}>
          想让 AI 下次顺便帮你看一眼某个具体问题（例如「检查 8080 端口有没有掉」），写一句话点添加就行。
        </div>
        <div className={styles.actionRow}>
          <Input
            className="mb-w-full"
            value={quickCardTitle}
            onChange={(e) => onChangeQuickCardTitle(e.target.value)}
            placeholder="例如：每天检查磁盘剩余空间是否低于 20GB"
            onPressEnter={onAddQuickCard}
          />
          <Select
            className="mb-w-full"
            allowClear
            popupMatchSelectWidth={false}
            value={quickCardWorkspace || undefined}
            onChange={(v) => onChangeQuickCardWorkspace(v || '')}
            placeholder="关联项目（可选，默认不限）"
            options={workspaces.map((w) => ({ label: w.name, value: w.name }))}
          />
          <Button
            type="primary"
            size="small"
            icon={<PlusOutlined />}
            loading={addingCard}
            onClick={onAddQuickCard}
          >
            添加
          </Button>
        </div>

        {cards.length > 0 && (
          <div className={styles.iosGroup}>
            {cards.map((c) => (
              <div key={c.id} className={styles.iosRow}>
                <div className={styles.iosMain}>
                  <div className={styles.iosTitleLine}>
                    <span className="mb-text-sm">
                      <strong>{c.title}</strong>
                    </span>
                    {c.workspace && <Tag>{c.workspace}</Tag>}
                  </div>
                  {c.last_result && <div className={styles.iosDesc}>最近检查：{c.last_result}</div>}
                </div>
                <div className={styles.iosRight}>
                  <Switch
                    size="small"
                    checked={c.status === 'active'}
                    onChange={(checked) => onToggleCard(c, checked)}
                  />
                  <Popconfirm title="移除这条巡检项？" onConfirm={() => onDeleteCard(c.id)}>
                    <Button size="small" type="text" danger icon={<DeleteOutlined />} />
                  </Popconfirm>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      {showWorkers && workers.length > 0 && (
        <div className="mb-stack-8">
          <div className={styles.iosTitle}>后台自动编码记录</div>
          <div className={styles.iosDesc}>
            当「夜间研发」Bot 自动领任务写代码时，进度和预览链接会自动出现在这里。
          </div>
          <div className={styles.iosGroup}>
            {workers.slice(0, 8).map((w) => (
              <div key={w.id} className={styles.iosRow}>
                <div className={styles.iosMain}>
                  <div className={styles.iosTitleLine}>
                    <span className="mb-text-sm">
                      <strong>{w.workspace || w.id}</strong>
                    </span>
                    {w.branch && <Tag>{w.branch}</Tag>}
                    <StatusChip
                      tone={
                        w.status === 'completed'
                          ? 'success'
                          : w.status === 'running'
                            ? 'accent'
                            : 'danger'
                      }
                    >
                      {w.status === 'completed'
                        ? '已完成'
                        : w.status === 'running'
                          ? '运行中'
                          : '失败'}
                    </StatusChip>
                  </div>
                  <div className={styles.iosDesc}>{w.prompt}</div>
                </div>
                {w.preview_url && (
                  <Button
                    size="small"
                    type="link"
                    icon={<ExportOutlined />}
                    href={isSafeNavigableUrl(w.preview_url) ? w.preview_url : undefined}
                    target="_blank"
                    rel="noopener noreferrer"
                  >
                    预览
                  </Button>
                )}
              </div>
            ))}
          </div>
        </div>
      )}
    </>
  );
}
