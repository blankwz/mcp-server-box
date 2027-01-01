import { Button, Empty } from 'antd';
import { Banner } from '../../../components/ui';
import { useNavigation } from '../../../utils/navigation';
import { BotChatroomWorkspace } from '../../bots/BotChatroomWorkspace';
import type { BotBlueprintItem } from '../../bots/botFactoryTypes';
import type { BotFactoryController } from '../hooks/useBotFactoryController';
import styles from '../chatHub.module.css';

export interface BotCollabPaneProps {
  controller: BotFactoryController;
  pollingActive: boolean;
  sidebarPortalTarget: HTMLDivElement | null;
  initialBotId?: string;
  onSyncTryChat?: (bot: BotBlueprintItem) => void;
  geminiWebReachable?: boolean;
  onPushDispatchToBridge?: (payload: {
    prompt: string;
    workspace: string;
    botName: string;
    dispatchIds: string[];
  }) => Promise<void>;
}

export function BotCollabPane({
  controller: b,
  pollingActive,
  sidebarPortalTarget,
  initialBotId,
  onSyncTryChat,
  geminiWebReachable = false,
  onPushDispatchToBridge,
}: BotCollabPaneProps) {
  const { navigate } = useNavigation();

  const selectedAccount = b.selectedAccount;
  const accountHealth = selectedAccount ? b.computeAccountHealth(selectedAccount) : null;
  const accountHb = accountHealth?.hb || null;

  return (
    <div className={styles.botCollabWrap}>
      {!selectedAccount ? (
        <div className={styles.emptyHubWrap}>
          <Empty description="还没有已授权的 AI 账号。请先前往「AI 授权」连接一个 AI（例如 Gemini 网页版或 Claude），再回来开启 Bot 协作。">
            <Button type="primary" onClick={() => navigate('connections')}>
              前往「AI 授权」添加账号
            </Button>
          </Empty>
        </div>
      ) : (
        <>
          {accountHealth?.status === 'mismatch' && (
            <Banner tone="danger">
              {accountHb?.last_verify_note ||
                '检测到其他 AI 账号误用了本账号的启动提示词，后端已自动拦截防串跑。请切回当前 AI 账号重新粘贴发送。'}
            </Banner>
          )}

          <BotChatroomWorkspace
            hideInternalSidebar
            sidebarPortalTarget={sidebarPortalTarget}
            pollingActive={pollingActive}
            initialBotId={initialBotId}
            onPendingQuestionsCountChange={b.setNeedsYouCount}
            onSyncTryChat={onSyncTryChat}
            geminiWebReachable={geminiWebReachable}
            onPushDispatchToBridge={onPushDispatchToBridge}
            workspaces={b.workspaces}
            selectedWs={b.selectedWs}
            onSelectWs={b.setSelectedWs}
            bots={b.currentAccountBots}
            templates={b.templates}
            workers={b.workers}
            roomActivity={b.syncState?.room_latest_activity || {}}
            roomActiveCounts={b.syncState?.room_active_counts || {}}
            botActiveCounts={b.syncState?.bot_active_counts || {}}
            accountConnected={accountHealth?.status === 'active'}
            selectedAccount={selectedAccount}
            mcpMention={b.mcpMention}
            onOpenNewBot={(wsName) => {
              b.setCustomWorkspace(wsName);
              b.setCustomOpen(true);
            }}
            onEditBot={(bot) => b.setEditingBot({ ...bot })}
            onOpenSettings={(tab) => {
              b.setSettingsTab(tab || 'bots');
              b.setSettingsOpen(true);
            }}
            onRefreshBots={() => void b.load(true)}
          />
        </>
      )}
    </div>
  );
}
