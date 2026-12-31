import { Button, Segmented, Tooltip } from 'antd';
import {
  AppstoreOutlined,
  BookOutlined,
  ChromeOutlined,
  CodeOutlined,
  LinkOutlined,
  ReloadOutlined,
  SettingOutlined,
} from '@ant-design/icons';

interface GeminiWebTopActionsProps {
  backendMode: 'extension' | 'sidecar';
  isExtMode: boolean;
  reachable: boolean;
  actionBusy: boolean;
  loading: boolean;
  isDirty: boolean;
  extTabCount: number;
  accountCount: number;
  modelCount: number;
  onSwitchBackendMode: (mode: 'extension' | 'sidecar') => void;
  onOpenGuide: () => void;
  onOpenProfiles: () => void;
  onOpenConn: () => void;
  onOpenModels: () => void;
  onOpenSettings: () => void;
  onReload: () => void;
}

export function GeminiWebTopActions({
  backendMode,
  isExtMode,
  reachable,
  actionBusy,
  loading,
  isDirty,
  extTabCount,
  accountCount,
  modelCount,
  onSwitchBackendMode,
  onOpenGuide,
  onOpenProfiles,
  onOpenConn,
  onOpenModels,
  onOpenSettings,
  onReload,
}: GeminiWebTopActionsProps) {
  return (
    <>
      <Tooltip title="Chrome 插件：直控已登录的浏览器标签页（零风控）；Go 边车：使用 Cookie 协议在后台直连">
        <span>
          <Segmented
            size="small"
            disabled={actionBusy}
            value={backendMode}
            options={[
              { label: 'Chrome 插件', value: 'extension' },
              { label: 'Go 边车', value: 'sidecar' },
            ]}
            onChange={(val) => onSwitchBackendMode(val as 'extension' | 'sidecar')}
          />
        </span>
      </Tooltip>
      <Tooltip title="查看插件配对步骤、两种运行模式对比与常见问题排查">
        <Button size="small" icon={<BookOutlined />} onClick={onOpenGuide}>
          使用指南
        </Button>
      </Tooltip>
      {isExtMode && (
        <Tooltip title="配置化管理 Web AI 网页 DOM 选择器与模拟点击规则，保存后热推送至扩展无需重装">
          <Button size="small" icon={<CodeOutlined />} onClick={onOpenProfiles}>
            站点配方
          </Button>
        </Tooltip>
      )}
      <Tooltip
        title={
          isExtMode
            ? '查看配对 Token、导出内置 Chrome 扩展及管理在线标签页'
            : '管理 Go 边车进程与导入/核验 Google Cookie 账号'
        }
      >
        <Button
          size="small"
          type={reachable ? 'default' : 'primary'}
          icon={isExtMode ? <ChromeOutlined /> : <LinkOutlined />}
          onClick={onOpenConn}
        >
          {isExtMode ? `配对与标签页 (${extTabCount})` : `账号与引擎 (${accountCount})`}
        </Button>
      </Tooltip>
      {!isExtMode && (
        <Tooltip title="查看并筛选当前 Go 边车返回的可用模型列表">
          <Button size="small" icon={<AppstoreOutlined />} onClick={onOpenModels}>
            模型 ({modelCount})
          </Button>
        </Tooltip>
      )}
      <Tooltip title="配置端口、超时时间、默认模型、连续会话与扩展配对参数">
        <Button size="small" icon={<SettingOutlined />} onClick={onOpenSettings}>
          {isDirty ? '设置 *' : '设置'}
        </Button>
      </Tooltip>
      <Tooltip title="重新拉取插件/边车连接状态、在线标签页与模型列表">
        <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={onReload} />
      </Tooltip>
    </>
  );
}
