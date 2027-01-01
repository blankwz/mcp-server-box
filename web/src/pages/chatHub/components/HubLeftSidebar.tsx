import { Drawer, Segmented, Space, Tooltip } from 'antd';
import { MessageOutlined, RobotOutlined } from '@ant-design/icons';
import type { ChatHubSection } from '../../../utils/chatHubPluginsMeta';
import type { DirectChatController } from '../hooks/useDirectChatController';
import type { GeminiBridgeRuntime } from '../hooks/useGeminiBridgeRuntime';
import { DirectSidebarSlot } from './DirectSidebarSlot';
import styles from '../chatHub.module.css';

export interface HubLeftSidebarProps {
  isMobile: boolean;
  open: boolean;
  onCloseMobile: () => void;
  showSectionSwitcher: boolean;
  section: ChatHubSection;
  onChangeSection: (next: ChatHubSection) => void;
  needsYouCount: number;
  hasActiveDirectStream?: boolean;
  directController: DirectChatController;
  bridge: GeminiBridgeRuntime;
  onBotSidebarHostRef: (el: HTMLDivElement | null) => void;
}

export function HubLeftSidebar({
  isMobile,
  open,
  onCloseMobile,
  showSectionSwitcher,
  section,
  onChangeSection,
  needsYouCount,
  hasActiveDirectStream = false,
  directController: c,
  bridge,
  onBotSidebarHostRef,
}: HubLeftSidebarProps) {
  const innerContent = (
    <>
      {showSectionSwitcher && (
        <div className={styles.leftSectionSwitch}>
          <Segmented
            block
            size="small"
            value={section}
            onChange={(val) => onChangeSection(val as ChatHubSection)}
            options={[
              {
                value: 'direct',
                label: (
                  <Tooltip title="实时与 AI 聊天、写代码，或使用免 API 网页版 Gemini">
                    <Space size={4}>
                      <MessageOutlined />
                      <span>对话</span>
                      {section === 'bot' && hasActiveDirectStream && (
                        <span className={styles.streamingPulse} title="后台有正在进行的对话生成" />
                      )}
                    </Space>
                  </Tooltip>
                ),
              },
              {
                value: 'bot',
                label: (
                  <Tooltip title="给项目派发后台巡检、审查与自动修复任务，需要你拍板再提醒">
                    <Space size={4}>
                      <RobotOutlined />
                      <span>自动任务</span>
                      {needsYouCount > 0 && (
                        <span className={styles.needsYouBadge}>{needsYouCount}</span>
                      )}
                    </Space>
                  </Tooltip>
                ),
              },
            ]}
          />
        </div>
      )}

      <div className={styles.leftSlotBody}>
        {section === 'direct' ? (
          <DirectSidebarSlot
            activeTransportKind={c.activeTransportKind}
            capabilities={c.capabilities}
            sessions={c.store.sessions}
            activeSessionId={c.store.activeSessionId}
            streamingBySession={c.store.streamingBySession}
            onNewSession={() => {
              c.startNewSession();
              if (isMobile) onCloseMobile();
            }}
            onSelectSession={(s) => {
              c.selectSession(s);
              if (isMobile) onCloseMobile();
            }}
            onDeleteSession={c.store.deleteSession}
            onRenameSession={c.store.renameSession}
            onTogglePin={c.store.togglePinSession}
            bridge={bridge}
          />
        ) : (
          <div ref={onBotSidebarHostRef} className="mb-stack-8" />
        )}
      </div>
    </>
  );

  if (isMobile) {
    return (
      <Drawer
        title="对话工作台导航"
        placement="left"
        width={300}
        open={open}
        onClose={onCloseMobile}
      >
        <div className={styles.drawerBody}>{innerContent}</div>
      </Drawer>
    );
  }

  if (!open) return null;

  return <aside className={styles.leftSidebar}>{innerContent}</aside>;
}
