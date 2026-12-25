import {
  AppstoreOutlined,
  BarChartOutlined,
  CloudServerOutlined,
  CopyOutlined,
  GlobalOutlined,
  MessageOutlined,
  RobotOutlined,
  SearchOutlined,
  ToolOutlined,
} from '@ant-design/icons';
import styles from '../pages/plugins/plugins.module.css';

export function renderPluginIcon(icon?: string | null, kind?: string) {
  if (
    icon &&
    (icon.startsWith('https://') || icon.startsWith('http://') || icon.startsWith('data:image/'))
  ) {
    return <img src={icon} alt="" className={styles.iconImg} />;
  }
  switch (icon) {
    case 'robot':
      return <RobotOutlined />;
    case 'bar-chart':
      return <BarChartOutlined />;
    case 'cloud-server':
      return <CloudServerOutlined />;
    case 'copy':
      return <CopyOutlined />;
    case 'global':
      return <GlobalOutlined />;
    case 'search':
      return <SearchOutlined />;
    case 'tool':
      return <ToolOutlined />;
    case 'message':
      return <MessageOutlined />;
    default:
      if (kind === 'tools') return <ToolOutlined />;
      return <AppstoreOutlined />;
  }
}
