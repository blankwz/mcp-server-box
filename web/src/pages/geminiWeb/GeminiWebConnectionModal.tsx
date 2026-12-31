import { Button, Input, Modal, Popconfirm, Switch, Table, message } from 'antd';
import {
  DeleteOutlined,
  DownloadOutlined,
  ImportOutlined,
  PlayCircleOutlined,
  StopOutlined,
  SyncOutlined,
  ToolOutlined,
} from '@ant-design/icons';
import { CodeBlock, CopyText, StatusChip } from '../../components/ui';
import { downloadExtensionZip } from './GeminiWebGuideModal';
import {
  formatAccountUsage,
  getExtTabKey,
  type BridgeAccountItem,
  type ExtTabInfo,
  type GeminiWebStatus,
} from './geminiWebTypes';
import styles from '../plugins/pluginWorkbench.module.css';

interface ConnectionModalProps {
  open: boolean;
  onClose: () => void;
  isExtMode: boolean;
  status: GeminiWebStatus | null;
  bridgeAlive: boolean;
  extTabs: ExtTabInfo[];
  accounts: BridgeAccountItem[];
  cookieInput: string;
  onChangeCookieInput: (val: string) => void;
  accountBusy: boolean;
  actionBusy: boolean;
  installing: boolean;
  onRotateExtensionToken: () => void;
  onExtTabAction: (tabKey: string, action: 'stop' | 'new-chat') => void;
  onSelectExtTab: (tabKey: string) => void;
  onImportChrome: () => void;
  onImportCdp: () => void;
  onImportCookie: () => void;
  onToggleAccount: (id: string, enabled: boolean) => void;
  onFetchAccountUsage: (id: string) => void;
  onVerifyAccount: (id: string) => void;
  onDeleteAccount: (id: string) => void;
  onSelectAccount: (id: string) => void;
  onInstall: () => void;
  onStart: () => void;
  onStop: () => void;
  onKeepalive: (force: boolean) => void;
}

export function GeminiWebConnectionModal({
  open,
  onClose,
  isExtMode,
  status,
  bridgeAlive,
  extTabs,
  accounts,
  cookieInput,
  onChangeCookieInput,
  accountBusy,
  actionBusy,
  installing,
  onRotateExtensionToken,
  onExtTabAction,
  onSelectExtTab,
  onImportChrome,
  onImportCdp,
  onImportCookie,
  onToggleAccount,
  onFetchAccountUsage,
  onVerifyAccount,
  onDeleteAccount,
  onSelectAccount,
  onInstall,
  onStart,
  onStop,
  onKeepalive,
}: ConnectionModalProps) {
  return (
    <Modal
      open={open}
      onCancel={onClose}
      footer={null}
      width={860}
      title={isExtMode ? 'Chrome 插件配对与标签页管理' : 'Go 边车引擎与账号管理'}
    >
      {isExtMode ? (
        <div className="mb-stack-16">
          <div className={styles.formGrid2}>
            <div className={styles.formField}>
              <span className={styles.fieldLabel}>1. 本机 WebSocket 地址（填入插件）</span>
              <CopyText text={status?.extension_ws_url || 'ws://127.0.0.1:18787/ws/gemini-web-ext'} mono />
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
                  <Button size="small" loading={actionBusy}>
                    重置 Token
                  </Button>
                </Popconfirm>
              </div>
            </div>
          </div>

          <div className={styles.formField}>
            <div className="mb-row-between">
              <span className={styles.fieldLabel}>3. Chrome 扩展加载步骤</span>
              <Button
                size="small"
                type="primary"
                icon={<DownloadOutlined />}
                onClick={() => {
                  void downloadExtensionZip()
                    .then(() => message.success('已导出 Chrome 插件压缩包'))
                    .catch((e: unknown) =>
                      message.error(e instanceof Error ? e.message : '导出失败')
                    );
                }}
              >
                导出插件 (.zip)
              </Button>
            </div>
            <CodeBlock
              code={
                '1. 点击右侧「导出插件 (.zip)」并解压（或在仓库使用 extensions/gemini-web-bridge）\n' +
                '2. Chrome 打开 chrome://extensions/ 并开启右上角「开发者模式」→「加载已解压的扩展程序」\n' +
                '3. 点开扩展弹窗粘贴上方 WebSocket 地址与配对 Token，再打开或刷新 https://gemini.google.com 即可'
              }
            />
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
                width: 112,
                render: (val: string | undefined) => val || 'Chrome',
              },
              { title: 'Tab ID', dataIndex: 'tab_id', key: 'tab_id', width: 84 },
              { title: '标签页标题', dataIndex: 'title', key: 'title' },
              { title: '当前网页模型', dataIndex: 'model', key: 'model' },
              {
                title: '状态',
                dataIndex: 'busy',
                key: 'busy',
                width: 88,
                render: (busy: boolean) => (
                  <StatusChip tone={busy ? 'warning' : 'success'}>{busy ? '生成中' : '空闲'}</StatusChip>
                ),
              },
              {
                title: '操作',
                key: 'actions',
                render: (_, row) => {
                  const rowKey = getExtTabKey(row);
                  return (
                    <div className="mb-row">
                      <Button
                        size="small"
                        type="link"
                        onClick={() => {
                          onSelectExtTab(rowKey);
                          onClose();
                        }}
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
      ) : (
        <div className="mb-stack-16">
          <div className="mb-row-wrap">
            <Button
              size="small"
              type="primary"
              icon={<ToolOutlined />}
              loading={installing}
              onClick={onInstall}
            >
              {status?.installed ? '重新编译引擎' : '编译本地引擎'}
            </Button>
            {status?.mode !== 'external' &&
              (status?.managed_by_sidecar ? (
                <Popconfirm
                  title="确认停止 gemini-web-bridge 边车进程？"
                  onConfirm={onStop}
                  okText="确认停止"
                  cancelText="取消"
                  okButtonProps={{ danger: true }}
                >
                  <Button size="small" danger icon={<StopOutlined />} loading={actionBusy}>
                    停止边车
                  </Button>
                </Popconfirm>
              ) : (
                <Button
                  size="small"
                  icon={<PlayCircleOutlined />}
                  loading={actionBusy}
                  disabled={!status?.installed}
                  onClick={onStart}
                >
                  启动边车
                </Button>
              ))}
            <Button
              size="small"
              icon={<SyncOutlined />}
              loading={actionBusy}
              disabled={!status?.installed}
              onClick={() => onKeepalive(false)}
            >
              CDP 保活
            </Button>
            <Popconfirm
              title="强制通过本机 Chrome CDP 刷新会话 Cookie？"
              description="仅当账号掉线或可用模型数为 0 时建议强制刷新。"
              okText="强制刷新"
              cancelText="取消"
              onConfirm={() => onKeepalive(true)}
            >
              <Button size="small" loading={actionBusy} disabled={!status?.installed}>
                强制刷新
              </Button>
            </Popconfirm>
            <Button
              size="small"
              icon={<ImportOutlined />}
              loading={accountBusy}
              disabled={!bridgeAlive}
              onClick={onImportChrome}
            >
              从本机 Chrome 导入
            </Button>
            <Button
              size="small"
              icon={<SyncOutlined />}
              loading={accountBusy}
              disabled={!bridgeAlive}
              onClick={onImportCdp}
            >
              从 CDP 导入
            </Button>
          </div>

          <div className={styles.formGrid2}>
            <div className={styles.formField}>
              <span className={styles.fieldLabel}>粘贴 Cookie / cURL 快速导入</span>
              <Input.TextArea
                rows={2}
                value={cookieInput}
                onChange={(e) => onChangeCookieInput(e.target.value)}
                placeholder="支持 __Secure-1PSID=...; __Secure-1PSIDTS=... 或浏览器 Copy as cURL"
                disabled={!bridgeAlive}
              />
            </div>
            <div className={styles.formField}>
              <span className={styles.fieldLabel}>操作</span>
              <Button
                type="primary"
                size="small"
                icon={<ImportOutlined />}
                loading={accountBusy}
                disabled={!bridgeAlive || !cookieInput.trim()}
                onClick={onImportCookie}
              >
                导入 Cookie
              </Button>
            </div>
          </div>

          <Table<BridgeAccountItem>
            size="small"
            rowKey="account_id"
            pagination={false}
            dataSource={accounts}
            locale={{ emptyText: bridgeAlive ? '暂无已导入账号，请点击上方按钮导入' : '请先启动本地桥接引擎' }}
            columns={[
              { title: '账号 ID', dataIndex: 'account_id', key: 'account_id' },
              { title: '邮箱', dataIndex: 'email', key: 'email', render: (v?: string) => v || '-' },
              {
                title: '额度',
                dataIndex: 'usage',
                key: 'usage',
                render: (u?: Record<string, unknown> | null) => formatAccountUsage(u),
              },
              {
                title: '状态',
                dataIndex: 'state',
                key: 'state',
                render: (v: string, row: BridgeAccountItem) => (
                  <>
                    <StatusChip tone={v === 'ready' || v === 'available' ? 'success' : 'warning'}>{v}</StatusChip>
                    {row.error ? ` ${row.error}` : ''}
                  </>
                ),
              },
              {
                title: '启用',
                key: 'enabled',
                width: 68,
                render: (_, row) => (
                  <Switch
                    size="small"
                    checked={row.state !== 'disabled' && row.enabled !== false}
                    disabled={accountBusy}
                    onChange={(checked) => onToggleAccount(row.account_id, checked)}
                  />
                ),
              },
              {
                title: '操作',
                key: 'actions',
                render: (_, row) => (
                  <div className="mb-row">
                    <Button
                      size="small"
                      type="link"
                      onClick={() => {
                        onSelectAccount(row.account_id);
                        onClose();
                      }}
                    >
                      去对话
                    </Button>
                    <Button
                      size="small"
                      type="link"
                      disabled={accountBusy}
                      onClick={() => onFetchAccountUsage(row.account_id)}
                    >
                      查额度
                    </Button>
                    <Button
                      size="small"
                      type="link"
                      disabled={accountBusy}
                      onClick={() => onVerifyAccount(row.account_id)}
                    >
                      核验
                    </Button>
                    <Popconfirm
                      title={`确认移除账号 ${row.account_id}？`}
                      okText="确认删除"
                      cancelText="取消"
                      okButtonProps={{ danger: true }}
                      onConfirm={() => onDeleteAccount(row.account_id)}
                    >
                      <Button size="small" type="link" danger icon={<DeleteOutlined />} disabled={accountBusy}>
                        删除
                      </Button>
                    </Popconfirm>
                  </div>
                ),
              },
            ]}
          />
        </div>
      )}
    </Modal>
  );
}
