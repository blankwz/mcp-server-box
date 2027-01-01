import { Input, Segmented } from 'antd';
import { SearchOutlined } from '@ant-design/icons';
import type { ActiveDispatchCount } from '../../components/BotControlDiagram';
import { RelativeTime, StatusChip } from '../../components/ui';
import type { BotBlueprintItem, BotTemplateItem } from './botFactoryTypes';
import styles from './BotChatroomWorkspace.module.css';

export interface SidebarChannelOption {
  key: string;
  label: string;
  aliases: string[];
  wsValue: string;
  lastAt: string;
  activeScore: number;
}

export type SidebarBotEntry =
  | { kind: 'bot'; key: string; bot: BotBlueprintItem }
  | { kind: 'preset'; key: string; tpl: BotTemplateItem; title: string };

interface Props {
  viewMode: 'project' | 'bot';
  totalChannelsCount: number;
  totalBotsCount: number;
  sidebarQuery: string;
  channels: SidebarChannelOption[];
  botEntries: SidebarBotEntry[];
  bots: BotBlueprintItem[];
  selectedWs: string;
  selectedBotId: string;
  roomActiveCounts: Record<string, ActiveDispatchCount>;
  botActiveCounts: Record<string, ActiveDispatchCount>;
  onChangeViewMode: (next: 'project' | 'bot') => void;
  onChangeSidebarQuery: (q: string) => void;
  onSelectWs: (ws: string) => void;
  onSelectBotId: (botKey: string) => void;
  embedded?: boolean;
}

export function BotChatroomSidebar({
  viewMode,
  totalChannelsCount,
  totalBotsCount,
  sidebarQuery,
  channels,
  botEntries,
  bots,
  selectedWs,
  selectedBotId,
  roomActiveCounts,
  botActiveCounts,
  onChangeViewMode,
  onChangeSidebarQuery,
  onSelectWs,
  onSelectBotId,
  embedded = false,
}: Props) {
  return (
    <aside className={embedded ? 'mb-stack-8' : styles.sidebar}>
      <div className={styles.sidebarHeader}>
        <Segmented
          block
          size="small"
          value={viewMode}
          onChange={(v) => {
            onChangeViewMode(v as 'project' | 'bot');
            onChangeSidebarQuery('');
          }}
          options={[
            { label: `按项目 (${totalChannelsCount})`, value: 'project' },
            { label: `按 Bot (${totalBotsCount})`, value: 'bot' },
          ]}
        />
        <Input
          size="small"
          allowClear
          className={styles.sidebarSearch}
          prefix={<SearchOutlined className="mb-muted" />}
          value={sidebarQuery}
          onChange={(e) => onChangeSidebarQuery(e.target.value)}
          placeholder={viewMode === 'project' ? '搜项目名或别名...' : '搜 Bot 名称...'}
        />
      </div>
      <div className={styles.channelList}>
        {viewMode === 'project' ? (
          channels.length === 0 ? (
            <div className="mb-p-12 mb-text-xs mb-muted">未找到匹配的项目</div>
          ) : (
            channels.map((ch) => {
              const patrolActive = bots.filter(
                (b) =>
                  b.status === 'active' &&
                  b.bot_kind !== 'workflow' &&
                  (b.workspace || '').trim() === ch.wsValue
              ).length;
              const live = roomActiveCounts[ch.key];
              const isSelected = selectedWs === ch.key;
              return (
                <button
                  key={ch.key}
                  type="button"
                  className={`${styles.channelItem} ${isSelected ? styles.channelItemActive : ''}`}
                  onClick={() => onSelectWs(ch.key)}
                >
                  <div className={styles.channelMain}>
                    <span className={styles.channelName} title={ch.label}>
                      {ch.label}
                    </span>
                    <span className={styles.channelMeta}>
                      {ch.lastAt ? (
                        <>
                          最近 <RelativeTime value={ch.lastAt} />
                        </>
                      ) : patrolActive > 0 ? (
                        `${patrolActive} 个值守 Bot`
                      ) : (
                        '按需派单'
                      )}
                    </span>
                  </div>
                  <div className={styles.sidebarBadgeGroup}>
                    {live && live.running > 0 ? (
                      <span className={`${styles.liveBadge} ${styles.liveBadgeRunning}`}>
                        <span className={styles.pulseDot} />
                        执行 {live.running}
                      </span>
                    ) : live && live.waiting > 0 ? (
                      <span className={`${styles.liveBadge} ${styles.liveBadgeWaiting}`}>
                        待接 {live.waiting}
                      </span>
                    ) : live && live.queued > 0 ? (
                      <span className={`${styles.liveBadge} ${styles.liveBadgeQueued}`}>
                        排队 {live.queued}
                      </span>
                    ) : patrolActive > 0 ? (
                      <StatusChip tone="success" dot>
                        值班
                      </StatusChip>
                    ) : null}
                  </div>
                </button>
              );
            })
          )
        ) : botEntries.length === 0 ? (
          <div className="mb-p-12 mb-text-xs mb-muted">
            {sidebarQuery.trim()
              ? '未找到匹配的 Bot'
              : '暂无可用的 Bot，请点击「新建自定义 Bot」创建。'}
          </div>
        ) : (
          botEntries.map((entry) => {
            const isSelected = selectedBotId === entry.key;
            if (entry.kind === 'preset') {
              return (
                <button
                  key={entry.key}
                  type="button"
                  className={`${styles.channelItem} ${isSelected ? styles.channelItemActive : ''}`}
                  onClick={() => onSelectBotId(entry.key)}
                >
                  <div className={styles.channelMain}>
                    <span className={styles.channelName}>{entry.title}</span>
                    <span className={styles.channelMeta}>发项目名即自动激活</span>
                  </div>
                  <span className={`${styles.softBadge} ${styles.softBadgeCyan}`}>预设</span>
                </button>
              );
            }
            const b = entry.bot;
            const isWf = b.bot_kind === 'workflow';
            const live = botActiveCounts[b.id];
            return (
              <button
                key={entry.key}
                type="button"
                className={`${styles.channelItem} ${isSelected ? styles.channelItemActive : ''}`}
                onClick={() => onSelectBotId(entry.key)}
              >
                <div className={styles.channelMain}>
                  <span className={styles.channelName}>{b.name}</span>
                  <span className={styles.channelMeta}>
                    {isWf ? '按需流程' : b.workspace ? `值守 · ${b.workspace}` : '全局值守'}
                  </span>
                </div>
                <div className={styles.sidebarBadgeGroup}>
                  {live && live.running > 0 ? (
                    <span className={`${styles.liveBadge} ${styles.liveBadgeRunning}`}>
                      <span className={styles.pulseDot} />
                      {live.running}
                    </span>
                  ) : live && live.waiting > 0 ? (
                    <span className={`${styles.liveBadge} ${styles.liveBadgeWaiting}`}>
                      {live.waiting}
                    </span>
                  ) : (
                    <span className={`${styles.softBadge} ${isWf ? styles.softBadgeAccent : ''}`}>
                      {isWf ? '流程' : '值守'}
                    </span>
                  )}
                </div>
              </button>
            );
          })
        )}
      </div>
    </aside>
  );
}
