import { useState } from 'react';
import { Button, InputNumber, Popconfirm, Switch, Table, message } from 'antd';
import {
  ChromeOutlined,
  DownloadOutlined,
  EditOutlined,
  ReloadOutlined,
  SaveOutlined,
} from '@ant-design/icons';
import { CodeBlock, CopyText, StatusChip } from '../../../components/ui';
import { downloadExtensionZip } from '../GeminiWebGuideModal';
import { GeminiWebProfilesModal } from '../GeminiWebProfilesModal';
import { getExtTabKey, type ExtTabInfo, type GeminiWebStatus } from '../geminiWebTypes';
import styles from '../../plugins/pluginWorkbench.module.css';

interface ChromeControlTabProps {
  status: GeminiWebStatus | null;
  extTabs: ExtTabInfo[];
  actionBusy: boolean;
  saving: boolean;
  isDirty: boolean;
  timeoutInput: number;
  continueSessionInput: boolean;
  onChangeTimeout: (v: number) => void;
  onChangeContinueSession: (v: boolean) => void;
  onRotateExtensionToken: () => void;
  onExtTabAction: (tabKey: string, action: 'stop' | 'new-chat') => void;
  onGoToChatWithTab: (tabKey: string) => void;
  onSaveConfig: () => void;
  onDiscardConfig: () => void;
}

export function ChromeControlTab({
  status,
  extTabs,
  actionBusy,
  saving,
  isDirty,
  timeoutInput,
  continueSessionInput,
  onChangeTimeout,
  onChangeContinueSession,
  onRotateExtensionToken,
  onExtTabAction,
  onGoToChatWithTab,
  onSaveConfig,
  onDiscardConfig,
}: ChromeControlTabProps) {
  const [downloading, setDownloading] = useState(false);
  const [profilesOpen, setProfilesOpen] = useState(false);

  const handleDownload = async () => {
    setDownloading(true);
    try {
      await downloadExtensionZip();
      message.success('已导出 Chrome 插件压缩包，解压后在 chrome://extensions/ 加载即可');
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '导出失败');
    } finally {
      setDownloading(false);
    }
  };

  return (
    <div className="mb-stack-16">
      {/* Pairing & Extension Download */}
      <div className={styles.surfaceCard}>
        <div className="mb-row-between">
          <div className="mb-row">
            <ChromeOutlined className="mb-accent" />
            <span className="mb-fw-600">Chrome 扩展配对与安装</span>
            <StatusChip tone={status?.extension_connected ? 'success' : 'warning'}>
              {status?.extension_connected ? '扩展已连接' : '等待扩展连接'}
            </StatusChip>
          </div>
          <div className="mb-row">
            <Button
              size="small"
              icon={<EditOutlined />}
              onClick={() => setProfilesOpen(true)}
            >
              多站点 DOM Profile 编辑器
            </Button>
            <Button
              size="small"
              type="primary"
              icon={<DownloadOutlined />}
              loading={downloading}
              onClick={() => void handleDownload()}
            >
              导出插件 (.zip)
            </Button>
          </div>
        </div>

        <div className={styles.formGrid2}>
          <div className={styles.formField}>
            <span className={styles.fieldLabel}>1. 本机 WebSocket 地址（填入 Chrome 扩展弹窗）</span>
            <CopyText
              text={status?.extension_ws_url || 'ws://127.0.0.1:8787/ws/gemini-web-ext'}
              mono
            />
          </div>
          <div className={styles.formField}>
            <span className={styles.fieldLabel}>2. 插件配对 Token（仅限本机环回）</span>
            <div className="mb-row-between">
              <CopyText text={status?.extension_token || ''} mono />
              <Popconfirm
                title="确认重新生成 Chrome 扩展配对 Token？"
                description="重置后旧连接会立即断开，需在 Chrome 扩展弹窗里粘贴新 Token。"
                okText="确认重置"
                cancelText="取消"
                onConfirm={onRotateExtensionToken}
              >
                <Button size="small" icon={<ReloadOutlined />} loading={actionBusy}>
                  重置 Token
                </Button>
              </Popconfirm>
            </div>
          </div>
        </div>

        <CodeBlock
          code={
            '1. 点击上方「导出插件 (.zip)」并解压（或在源码目录使用 extensions/gemini-web-bridge）\n' +
            '2. Chrome 打开 chrome://extensions/ 开启「开发者模式」→「加载已解压的扩展程序」\n' +
            '3. 点开扩展弹窗粘贴上方 WebSocket 地址与配对 Token，打开或刷新 https://gemini.google.com 即可上线'
          }
        />
      </div>

      {/* Online Browser Tabs Control */}
      <div className={styles.surfaceCard}>
        <div className="mb-row-between">
          <span className="mb-fw-600">已连接浏览器标签页 ({extTabs.length})</span>
          <span className="mb-text-xs mb-muted">
            每个标签页都会自动注册为独立的 To-API 模型（<code>chrome-tab-&lt;conn&gt;:&lt;tab_id&gt;</code>）
          </span>
        </div>

        <Table<ExtTabInfo>
          size="small"
          rowKey={(row) => getExtTabKey(row)}
          pagination={false}
          dataSource={extTabs}
          locale={{
            emptyText: status?.extension_connected
              ? '扩展已连接，请打开或刷新受支持的 Web AI 标签页'
              : '等待 Chrome 扩展连接...',
          }}
          columns={[
            {
              title: '浏览器',
              dataIndex: 'browser_label',
              key: 'browser_label',
              width: 120,
              render: (val: string | undefined) => val || 'Chrome',
            },
            { title: 'Tab ID', dataIndex: 'tab_id', key: 'tab_id', width: 84 },
            { title: '标签页标题', dataIndex: 'title', key: 'title' },
            {
              title: 'To-API 模型 ID',
              key: 'to_api_model',
              render: (_, row) => {
                const cid = (row.connection_id || '').trim();
                const mid = cid ? `chrome-tab-${cid}:${row.tab_id}` : `chrome-tab-${row.tab_id}`;
                return <CopyText text={mid} mono />;
              },
            },
            { title: '网页模型', dataIndex: 'model', key: 'model', width: 130 },
            {
              title: '状态',
              dataIndex: 'busy',
              key: 'busy',
              width: 88,
              render: (busy: boolean) => (
                <StatusChip tone={busy ? 'warning' : 'success'}>
                  {busy ? '生成中' : '空闲'}
                </StatusChip>
              ),
            },
            {
              title: '操作',
              key: 'actions',
              width: 180,
              render: (_, row) => {
                const rowKey = getExtTabKey(row);
                return (
                  <div className="mb-row">
                    <Button
                      size="small"
                      type="link"
                      onClick={() => onGoToChatWithTab(rowKey)}
                    >
                      去对话
                    </Button>
                    <Button
                      size="small"
                      type="link"
                      disabled={actionBusy}
                      onClick={() => onExtTabAction(rowKey, 'new-chat')}
                    >
                      新开对话
                    </Button>
                    <Button
                      size="small"
                      type="link"
                      danger
                      disabled={actionBusy || !row.busy}
                      onClick={() => onExtTabAction(rowKey, 'stop')}
                    >
                      中止
                    </Button>
                  </div>
                );
              },
            },
          ]}
        />
      </div>

      {/* Runtime Preferences */}
      <div className={styles.surfaceCard}>
        <div className="mb-row-between">
          <span className="mb-fw-600">Chrome 同步控制行为参数</span>
          <div className="mb-row">
            {isDirty && (
              <Button size="small" onClick={onDiscardConfig}>
                放弃更改
              </Button>
            )}
            <Button
              size="small"
              type="primary"
              icon={<SaveOutlined />}
              disabled={!isDirty}
              loading={saving}
              onClick={onSaveConfig}
            >
              保存设置
            </Button>
          </div>
        </div>

        <div className={styles.formGrid2}>
          <div className={styles.formField}>
            <span className={styles.fieldLabel}>单次响应等待超时 (15-600 秒)</span>
            <InputNumber
              className={styles.fullWidth}
              min={15}
              max={600}
              value={timeoutInput}
              onChange={(v) => onChangeTimeout(Number(v) || 180)}
            />
          </div>
          <div className={styles.toggleCard}>
            <div className={styles.toggleCardText}>
              <span className={styles.toggleCardTitle}>工作台默认续接当前标签页对话</span>
              <span className={styles.toggleCardDesc}>
                关闭后每次发送都会先点网页端新对话（外部 To-API 策略可在「To-API 对外网关」独立配置）
              </span>
            </div>
            <Switch
              size="small"
              checked={continueSessionInput}
              onChange={onChangeContinueSession}
            />
          </div>
        </div>
      </div>

      <GeminiWebProfilesModal
        open={profilesOpen}
        onClose={() => setProfilesOpen(false)}
        extTabs={extTabs}
      />
    </div>
  );
}
