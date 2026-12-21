import { Button } from 'antd';
import { ExclamationCircleOutlined, WarningOutlined } from '@ant-design/icons';
import { ServerStatus, isDemoMode } from '../../api';
import { GlobalApprovalBanner, usePendingApprovals } from '../GlobalApprovalBanner';
import styles from './shell.module.css';

export interface ShellBannerStackProps {
  status: ServerStatus | null;
  restartRequiredBind: string | null;
  pauseSubmitting: boolean;
  onResumeAll: () => void;
  onOpenNetworkSettings: () => void;
}

/**
 * Global single-banner slot (Section 5.3):
 * Strict priority: 1) Kill Switch (danger) > 2) Pending Approval (warning) > 3) Bind Restart Required (warning)
 */
export function ShellBannerStack({
  status,
  restartRequiredBind,
  pauseSubmitting,
  onResumeAll,
  onOpenNetworkSettings,
}: ShellBannerStackProps) {
  const { pending, decidingId, decide } = usePendingApprovals();

  if (isDemoMode()) {
    return (
      <div
        className={`${styles.globalBanner} ${styles.globalBannerWarn}`}
        role="status"
      >
        <div className={styles.bannerMain}>
          <ExclamationCircleOutlined />
          <span className="mb-fw-500">
            演示模式 (?demo=1)：当前展示的均为本地合成数据，未发起真实请求且已禁止写操作。
          </span>
        </div>
      </div>
    );
  }

  if (status?.kill_switch) {
    return (
      <div
        className={`${styles.globalBanner} ${styles.globalBannerDanger}`}
        role="alert"
      >
        <div className={styles.bannerMain}>
          <WarningOutlined />
          <span className="mb-fw-500">
            所有 AI 已暂停：所有调用均被拦下，AI 启动的后台程序已停止。
          </span>
        </div>
        <div className={styles.bannerActions}>
          <Button
            size="small"
            danger
            type="primary"
            loading={pauseSubmitting}
            onClick={onResumeAll}
          >
            恢复服务
          </Button>
        </div>
      </div>
    );
  }

  if (pending.length > 0) {
    return (
      <GlobalApprovalBanner
        pending={pending}
        decidingId={decidingId}
        onDecide={decide}
      />
    );
  }

  if (restartRequiredBind) {
    return (
      <div
        className={`${styles.globalBanner} ${styles.globalBannerWarn}`}
        role="status"
      >
        <div className={styles.bannerMain}>
          <ExclamationCircleOutlined />
          <span>
            服务监听地址已修改为 <code className={styles.bannerCode}>{restartRequiredBind}</code>，重启 MCP Box 后生效。
          </span>
        </div>
        <div className={styles.bannerActions}>
          <Button size="small" type="text" onClick={onOpenNetworkSettings}>
            查看设置
          </Button>
        </div>
      </div>
    );
  }

  return null;
}
