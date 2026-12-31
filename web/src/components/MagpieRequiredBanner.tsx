import { useState } from 'react';
import { Alert, Button, Space, message } from 'antd';
import { ApiOutlined, PoweroffOutlined } from '@ant-design/icons';
import { useNavigation } from '../utils/navigation';
import { toggleMagpieGateway } from '../utils/magpiePlugins';

export interface MagpieRequiredBannerProps {
  featureName?: string;
  description?: string;
  onEnabled?: () => void | Promise<void>;
  compact?: boolean;
}

export function MagpieRequiredBanner({
  featureName = '当前功能',
  description,
  onEnabled,
  compact = false,
}: MagpieRequiredBannerProps) {
  const { navigate } = useNavigation();
  const [enabling, setEnabling] = useState(false);

  const handleEnable = async () => {
    setEnabling(true);
    try {
      await toggleMagpieGateway(true);
      message.success('已开启 Magpie 网关并持久化保存');
      await onEnabled?.();
    } catch (e: unknown) {
      message.error(`开启 Magpie 网关失败：${e instanceof Error ? e.message : '未知错误'}`);
    } finally {
      setEnabling(false);
    }
  };

  return (
    <Alert
      type="warning"
      showIcon
      message={`Magpie 网关未开启（${featureName}需要此网关）`}
      description={
        compact
          ? undefined
          : description ||
            '点击右侧「一键开启」即可立即启用并持久化同步至插件中心与配置文件，不会丢失已保存的网关地址与密钥。'
      }
      action={
        <Space size={6} wrap>
          <Button
            size="small"
            type="primary"
            icon={<PoweroffOutlined />}
            loading={enabling}
            onClick={() => void handleEnable()}
          >
            一键开启
          </Button>
          <Button
            size="small"
            icon={<ApiOutlined />}
            onClick={() => navigate('plugin', { id: 'magpie-gateway' })}
          >
            网关设置
          </Button>
        </Space>
      }
    />
  );
}
