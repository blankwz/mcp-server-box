import { Button, Space, Tag } from 'antd';
import { PlayCircleOutlined } from '@ant-design/icons';
import { QUICK_PROMPTS } from '../../chat/chatTypes';
import type { DirectTransportKind } from '../hubTypes';
import { HubRouteIconDock, type HubRouteIconDockProps } from './HubRouteIconDock';
import styles from '../chatHub.module.css';

export interface HubWelcomeCardProps {
  activeTransportKind: DirectTransportKind;
  magpieEnabled: boolean;
  enablingMagpie: boolean;
  bridgeReachable: boolean;
  bridgeIsExtMode: boolean;
  bridgeActionBusy: boolean;
  routeDockProps: Omit<HubRouteIconDockProps, 'variant'>;
  onEnableMagpie: () => void;
  onStartSidecar: () => void;
  onQuickPrompt: (prompt: string, mode: 'ask' | 'agent') => void;
}

export function HubWelcomeCard({
  activeTransportKind,
  magpieEnabled,
  enablingMagpie,
  bridgeReachable,
  bridgeIsExtMode,
  bridgeActionBusy,
  routeDockProps,
  onEnableMagpie,
  onStartSidecar,
  onQuickPrompt,
}: HubWelcomeCardProps) {
  const isApiActive = activeTransportKind === 'magpie';
  const isWebActive = activeTransportKind !== 'magpie';
  const needsMagpieEnable = isApiActive && !magpieEnabled;
  const needsSidecarStart = isWebActive && !bridgeReachable && !bridgeIsExtMode;

  return (
    <div className={styles.welcomeContainer}>
      <div className={styles.welcomeHero}>
        <h2 className={styles.welcomeTitle}>对话工作台</h2>
        <p className={styles.welcomeSubtitle}>
          悬停下方小图标预览链路简图，点击查看单方案大图、切换与对应设置；或直接打字开聊。
        </p>
      </div>

      {/* Default compact 4-icon mode */}
      <HubRouteIconDock {...routeDockProps} variant="welcome" />

      {/* Show contextual CTA ONLY when the active route needs a 1-click unblock */}
      {(needsMagpieEnable || needsSidecarStart) && (
        <div className={styles.welcomeBlockerRow}>
          {needsMagpieEnable && (
            <Button
              size="small"
              type="primary"
              icon={<PlayCircleOutlined />}
              loading={enablingMagpie}
              onClick={onEnableMagpie}
            >
              一键开启 API 网关
            </Button>
          )}
          {needsSidecarStart && (
            <Button
              size="small"
              type="primary"
              icon={<PlayCircleOutlined />}
              loading={bridgeActionBusy}
              onClick={onStartSidecar}
            >
              启动 Go 边车
            </Button>
          )}
        </div>
      )}

      {/* Clickable starter prompts for the active direct mode */}
      {isApiActive && magpieEnabled && (
        <div className={styles.starterSection}>
          <div className={styles.starterLabel}>不知道怎么开口？点下面一句直接试：</div>
          <div className={styles.starterGrid}>
            {QUICK_PROMPTS.map((qp) => (
              <button
                key={qp.key}
                type="button"
                className={styles.starterBtn}
                onClick={() => onQuickPrompt(qp.prompt, qp.mode)}
              >
                <Space size={6}>
                  <Tag
                    color={qp.mode === 'agent' ? 'purple' : 'blue'}
                    className={styles.compactTag}
                  >
                    {qp.mode === 'agent' ? '协作执行' : '纯问答'}
                  </Tag>
                  <span className={styles.starterBtnTitle}>{qp.title}</span>
                </Space>
                <span className={styles.starterBtnDesc}>{qp.description}</span>
              </button>
            ))}
          </div>
        </div>
      )}

      {isWebActive && bridgeReachable && (
        <div className={styles.starterSection}>
          <div className={styles.starterLabel}>免 API 网页链路已在线，点下面一句快速测试：</div>
          <div className={styles.starterGrid}>
            <button
              type="button"
              className={styles.starterBtn}
              onClick={() => onQuickPrompt('用一句话告诉我你当前使用的模型，并确认已连通。', 'ask')}
            >
              <span className={styles.starterBtnTitle}>测试网页模型连通性</span>
              <span className={styles.starterBtnDesc}>快速验证当前标签页 / Go 边车是否正常响应</span>
            </button>
            <button
              type="button"
              className={styles.starterBtn}
              onClick={() => onQuickPrompt('帮我梳理当前项目的目录结构和最近待办任务。', 'ask')}
            >
              <span className={styles.starterBtnTitle}>让网页版结合本机项目回答</span>
              <span className={styles.starterBtnDesc}>配合自动 @McpHome 前缀直接回传调用本机工具</span>
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
