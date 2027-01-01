import { Button, Modal, Space } from 'antd';
import { AppstoreOutlined } from '@ant-design/icons';
import {
  HubTopologyGraph,
  type HubRouteId,
  type HubTopologyGraphProps,
} from './HubTopologyGraph';
import styles from '../chatHub.module.css';

export interface HubQuickGuideModalProps {
  open: boolean;
  onClose: () => void;
  topologyProps: HubTopologyGraphProps;
  onOpenPlugins: () => void;
}

export function HubQuickGuideModal({
  open,
  onClose,
  topologyProps,
  onOpenPlugins,
}: HubQuickGuideModalProps) {
  const handleSelectAndClose = async (route: HubRouteId) => {
    await topologyProps.onSelectRoute(route);
    onClose();
  };

  return (
    <Modal
      title="方案链路图与对应设置"
      open={open}
      onCancel={onClose}
      centered
      width={880}
      footer={
        <div className={styles.topoModalFooter}>
          <Space size={12} wrap>
            <Button
              size="small"
              icon={<AppstoreOutlined />}
              onClick={() => {
                onClose();
                onOpenPlugins();
              }}
            >
              插件中心管理
            </Button>
            <span className={styles.topoModalShortcuts}>
              <span className="mb-text-xs mb-muted">
                <kbd className={styles.guideKbd}>@</kbd> 挂载文件
              </span>
              <span className="mb-text-xs mb-muted">
                <kbd className={styles.guideKbd}>/</kbd> 快捷指令
              </span>
              <span className="mb-text-xs mb-muted">
                <kbd className={styles.guideKbd}>Ctrl+K</kbd> 跳转
              </span>
            </span>
          </Space>
          <Button type="primary" onClick={onClose}>
            关闭
          </Button>
        </div>
      }
    >
      <HubTopologyGraph
        {...topologyProps}
        onSelectRoute={handleSelectAndClose}
      />
    </Modal>
  );
}
