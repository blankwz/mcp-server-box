import { Button, Input, InputNumber, Modal, Popconfirm, Select, Switch, Table, Tooltip, message } from 'antd';
import {
  CheckOutlined,
  DeleteOutlined,
  DownloadOutlined,
  ImportOutlined,
  PlayCircleOutlined,
  QuestionCircleOutlined,
  SaveOutlined,
  StopOutlined,
  SyncOutlined,
  ToolOutlined,
} from '@ant-design/icons';
import { CodeBlock, CopyText, FilterBar, StatusChip } from '../../components/ui';
import { copyTextToClipboard } from '../../utils/clipboard';
import { downloadExtensionZip } from './GeminiWebGuideModal';
import styles from '../plugins/pluginWorkbench.module.css';

function FieldLabelWithTip({ label, tip }: { label: string; tip: string }) {
  return (
    <span className={styles.fieldLabel}>
      {label}{' '}
      <Tooltip title={tip}>
        <QuestionCircleOutlined className="mb-muted" />
      </Tooltip>
    </span>
  );
}

export function formatAccountUsage(u?: Record<string, unknown> | null): string {
  if (!u || typeof u !== 'object') return '-';
  const parts: string[] = [];
  const current = u.current as { used_ratio?: number; remaining?: number | null } | undefined;
  if (current && typeof current === 'object') {
    if (typeof current.remaining === 'number') {
      parts.push(`5h余 ${current.remaining}`);
    } else if (typeof current.used_ratio === 'number') {
      const remPct = Math.max(0, Math.round((1 - current.used_ratio) * 100));
      parts.push(`5h余 ${remPct}%`);
    }
  }
  const weekly = u.weekly as { used_ratio?: number; remaining?: number | null } | undefined;
  if (weekly && typeof weekly === 'object') {
    if (typeof weekly.remaining === 'number') {
      parts.push(`周余 ${weekly.remaining}`);
    } else if (typeof weekly.used_ratio === 'number') {
      const remPct = Math.max(0, Math.round((1 - weekly.used_ratio) * 100));
      parts.push(`周余 ${remPct}%`);
    }
  }
  if (typeof u.remaining_credits === 'number') {
    parts.push(`AI点 ${u.remaining_credits}`);
  }
  if (parts.length > 0) return parts.join(' · ');
  if (typeof u.tier === 'string' && u.tier) return `${u.tier}（无限流窗口）`;
  return '已核验';
}

export interface ExtTabInfo {
  tab_id: number;
  url: string;
  title: string;
  model: string;
  busy: boolean;
  site_id?: string;
  queue_depth?: number;
}

export interface GeminiWebStatus {
  installed: boolean;
  running: boolean;
  managed_by_sidecar: boolean;
  mode: string;
  backend_mode?: 'sidecar' | 'extension';
  extension_connected?: boolean;
  extension_tabs?: ExtTabInfo[];
  extension_token?: string;
  extension_ws_url?: string;
  base_url: string;
  admin_ui_url: string;
  bridge_base_path: string;
  bin_path: string | null;
  configured_bin_path: string;
  auth_dir: string;
  port: number;
  external_url: string;
  default_model: string;
  default_thinking_level: string;
  context_limit: number | null;
  continue_session: boolean;
  auto_start: boolean;
  cdp_address: string;
  timeout_secs: number;
  pid: number | null;
  reachable: boolean;
  total_models: number;
  available_models: number;
  unavailable_models: number;
  last_error: string | null;
}

export interface GeminiWebModel {
  id: string;
  display_name: string;
  thinking_levels: string[];
  input_modalities: string[];
  context_window: number | null;
  max_tokens: number | null;
  available_account_count: number | null;
}

export interface GeminiWebCatalog {
  models: GeminiWebModel[];
  unavailable: string[];
  excluded_by_limit: string[];
}

export interface BridgeAccountItem {
  account_id: string;
  email?: string;
  tier?: string;
  state: string;
  enabled?: boolean;
  models?: string[];
  error?: string;
  usage?: Record<string, unknown> | null;
}

export interface BridgeGemItem {
  id: string;
  display_name: string;
  gem_id?: string;
  kind: 'gem' | 'deep_research';
  predefined?: boolean;
  account_id: string;
}

export const THINKING_OPTIONS = [
  { value: '', label: '默认（跟随模型）' },
  { value: 'off', label: 'off' },
  { value: 'minimal', label: 'minimal' },
  { value: 'low', label: 'low' },
  { value: 'medium', label: 'medium' },
  { value: 'high', label: 'high' },
  { value: 'max', label: 'max' },
];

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
  onExtTabAction: (tabId: number, action: 'stop' | 'new-chat') => void;
  onSelectExtTab: (tabId: number) => void;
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
            rowKey="tab_id"
            pagination={false}
            dataSource={extTabs}
            locale={{
              emptyText: status?.extension_connected
                ? '扩展已连接，请打开或刷新 https://gemini.google.com 标签页'
                : '等待 Chrome 扩展连接...',
            }}
            columns={[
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
                render: (_, row) => (
                  <div className="mb-row">
                    <Button
                      size="small"
                      type="link"
                      onClick={() => {
                        onSelectExtTab(row.tab_id);
                        onClose();
                      }}
                    >
                      去对话
                    </Button>
                    <Button
                      size="small"
                      type="link"
                      disabled={actionBusy}
                      onClick={() => onExtTabAction(row.tab_id, 'new-chat')}
                    >
                      新开对话
                    </Button>
                    <Button
                      size="small"
                      type="link"
                      danger
                      disabled={actionBusy || !row.busy}
                      onClick={() => onExtTabAction(row.tab_id, 'stop')}
                    >
                      中止
                    </Button>
                  </div>
                ),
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

interface SettingsModalProps {
  open: boolean;
  onClose: () => void;
  isExtMode: boolean;
  status: GeminiWebStatus | null;
  bridgePath: string;
  isDirty: boolean;
  saving: boolean;
  actionBusy: boolean;
  portInput: number;
  externalUrlInput: string;
  binPathInput: string;
  defaultModelInput: string;
  defaultThinkingInput: string;
  contextLimitInput: number | null;
  continueSessionInput: boolean;
  autoStartInput: boolean;
  cdpAddressInput: string;
  timeoutInput: number;
  onChangePort: (v: number) => void;
  onChangeExternalUrl: (v: string) => void;
  onChangeBinPath: (v: string) => void;
  onChangeDefaultModel: (v: string) => void;
  onChangeDefaultThinking: (v: string) => void;
  onChangeContextLimit: (v: number | null) => void;
  onChangeContinueSession: (v: boolean) => void;
  onChangeAutoStart: (v: boolean) => void;
  onChangeCdpAddress: (v: string) => void;
  onChangeTimeout: (v: number) => void;
  onRotateExtensionToken: () => void;
  onSave: () => void;
  onDiscard: () => void;
}

export function GeminiWebSettingsModal({
  open,
  onClose,
  isExtMode,
  status,
  bridgePath,
  isDirty,
  saving,
  actionBusy,
  portInput,
  externalUrlInput,
  binPathInput,
  defaultModelInput,
  defaultThinkingInput,
  contextLimitInput,
  continueSessionInput,
  autoStartInput,
  cdpAddressInput,
  timeoutInput,
  onChangePort,
  onChangeExternalUrl,
  onChangeBinPath,
  onChangeDefaultModel,
  onChangeDefaultThinking,
  onChangeContextLimit,
  onChangeContinueSession,
  onChangeAutoStart,
  onChangeCdpAddress,
  onChangeTimeout,
  onRotateExtensionToken,
  onSave,
  onDiscard,
}: SettingsModalProps) {
  return (
    <Modal
      open={open}
      onCancel={onClose}
      width={760}
      title={isExtMode ? 'Chrome 插件模式设置' : 'Go 边车与桥接设置'}
      footer={
        <div className="mb-row-between">
          <div className="mb-row">
            <CopyText text={`${window.location.origin}${bridgePath}`} mono />
            <Button
              size="small"
              type="text"
              onClick={() => {
                const m = isExtMode ? 'gemini-web-ext' : defaultModelInput.trim() || 'gemini-auto';
                const cmd = `curl -X POST '${window.location.origin}${bridgePath}/chat/completions' -H 'Content-Type: application/json' -H 'Authorization: Bearer <YOUR_MCP_TOKEN>' -d '{"model":"${m}","stream":true,"messages":[{"role":"user","content":"hello"}]}'`;
                void copyTextToClipboard(cmd).then((ok) => {
                  if (ok) message.success('已复制 OpenAI 兼容 cURL 示例');
                  else message.error('复制失败，请手动复制');
                });
              }}
            >
              复制 cURL
            </Button>
          </div>
          <div className="mb-row">
            {isDirty && (
              <Button size="small" onClick={onDiscard}>
                放弃更改
              </Button>
            )}
            <Button size="small" onClick={onClose}>
              关闭
            </Button>
            <Button
              size="small"
              type="primary"
              icon={<SaveOutlined />}
              disabled={!isDirty}
              loading={saving}
              onClick={onSave}
            >
              保存配置
            </Button>
          </div>
        </div>
      }
    >
      {isExtMode ? (
        <div className="mb-stack-16">
          <div className={styles.formGrid2}>
            <div className={styles.formField}>
              <span className={styles.fieldLabel}>本机 WebSocket 地址（填入 Chrome 扩展）</span>
              <CopyText
                text={status?.extension_ws_url || 'ws://127.0.0.1:18787/ws/gemini-web-ext'}
                mono
              />
            </div>
            <div className={styles.formField}>
              <span className={styles.fieldLabel}>插件配对 Token（仅限本机环回）</span>
              <div className="mb-row-between">
                <CopyText text={status?.extension_token || ''} mono />
                <Popconfirm
                  title="确认重新生成 Chrome 扩展配对 Token？"
                  description="重置后旧连接会立即断开，需在 Chrome 扩展弹窗中粘贴新 Token。"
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

          <div className={styles.formGrid2}>
            <div className={styles.formField}>
              <span className={styles.fieldLabel}>请求超时 (15-600 秒)</span>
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
                <span className={styles.toggleCardTitle}>默认续接当前标签页对话</span>
                <span className={styles.toggleCardDesc}>关闭后，每次通过 API/MCP 调用都会在网页端新开对话</span>
              </div>
              <Switch
                size="small"
                checked={continueSessionInput}
                onChange={onChangeContinueSession}
              />
            </div>
          </div>
        </div>
      ) : (
        <div className="mb-stack-16">
          <div className={styles.formGrid3}>
            <div className={styles.formField}>
              <FieldLabelWithTip
                label="边车监听端口 (127.0.0.1)"
                tip="仅当默认的 18007 端口被本机其他程序占用时才需要修改，修改后需重启边车生效。"
              />
              <InputNumber
                className={styles.fullWidth}
                min={1024}
                max={65535}
                value={portInput}
                onChange={(v) => onChangePort(Number(v) || 18007)}
              />
            </div>
            <div className={styles.formField}>
              <FieldLabelWithTip
                label="默认模型 ID"
                tip="外部 API 或 MCP 调用未显式传 model 参数时的兜底模型；留空则自动使用 gemini-auto。"
              />
              <Input
                value={defaultModelInput}
                onChange={(e) => onChangeDefaultModel(e.target.value)}
                placeholder="gemini-auto"
              />
            </div>
            <div className={styles.formField}>
              <FieldLabelWithTip
                label="默认思考强度"
                tip="控制支持推理的 Gemini 模型默认思考深度（off~max）；日常使用保持「默认」即可，复杂编程题可调高。"
              />
              <Select
                className={styles.fullWidth}
                value={defaultThinkingInput}
                options={THINKING_OPTIONS}
                onChange={onChangeDefaultThinking}
              />
            </div>
          </div>

          <div className={styles.formGrid2}>
            <div className={styles.formField}>
              <FieldLabelWithTip
                label="外部环回地址（留空用内置边车）"
                tip="仅当你自己手动在外部启动了独立边车实例时填写（如 http://127.0.0.1:8007/v1）；填写后将不再由本程序托管启停。"
              />
              <Input
                value={externalUrlInput}
                onChange={(e) => onChangeExternalUrl(e.target.value)}
                placeholder="例如 http://127.0.0.1:8007/v1"
              />
            </div>
            <div className={styles.formField}>
              <FieldLabelWithTip
                label="自定义二进制路径（留空自动探测）"
                tip="如果你把 gemini-web-bridge.exe 放在了非默认目录，填它的完整路径即可直接调用，无需重新编译。"
              />
              <Input
                value={binPathInput}
                onChange={(e) => onChangeBinPath(e.target.value)}
                placeholder="自动探测 <config_dir>/bin/gemini-web-bridge"
              />
            </div>
          </div>

          <div className={styles.formGrid3}>
            <div className={styles.formField}>
              <FieldLabelWithTip
                label="上下文窗口上限（留空不限）"
                tip="用于过滤超过指定 Token 窗口的模型或限制外部客户端上报的最大上下文；一般留空即可。"
              />
              <InputNumber
                className={styles.fullWidth}
                min={8192}
                max={2000000}
                value={contextLimitInput}
                onChange={(v) => onChangeContextLimit(v == null ? null : Number(v))}
                placeholder="例如 131072"
              />
            </div>
            <div className={styles.formField}>
              <FieldLabelWithTip
                label="CDP 保活地址"
                tip="仅在使用「从 CDP 导入」或「CDP 保活」刷新 Cookie 时用到，需先用 --remote-debugging-port=9222 启动 Chrome。"
              />
              <Input
                value={cdpAddressInput}
                onChange={(e) => onChangeCdpAddress(e.target.value)}
                placeholder="127.0.0.1:9222"
              />
            </div>
            <div className={styles.formField}>
              <FieldLabelWithTip
                label="请求超时 (15-600 秒)"
                tip="单次对话最长等待时间；运行 Deep Research 或长代码生成时可调大到 300~600 秒。"
              />
              <InputNumber
                className={styles.fullWidth}
                min={15}
                max={600}
                value={timeoutInput}
                onChange={(v) => onChangeTimeout(Number(v) || 180)}
              />
            </div>
          </div>

          <div className={styles.toggleGrid}>
            <div className={styles.toggleCard}>
              <div className={styles.toggleCardText}>
                <FieldLabelWithTip
                  label="增量会话续传 (GEMINI_CONTINUE_SESSION)"
                  tip="开启后，边车在多轮对话时直接续接网页端历史上下文，无需每次重传全部聊天记录，速度更快。"
                />
                <span className={styles.toggleCardDesc}>多轮对话复用网页端上下文，降低重复发送开销</span>
              </div>
              <Switch size="small" checked={continueSessionInput} onChange={onChangeContinueSession} />
            </div>
            <div className={styles.toggleCard}>
              <div className={styles.toggleCardText}>
                <FieldLabelWithTip
                  label="随 mcp-server-box 自动启动边车"
                  tip="如果你长期使用 Go 边车模式作为后台 API 服务，开启后每次开机启动 mcp-server-box 会自动拉起边车。"
                />
                <span className={styles.toggleCardDesc}>主服务启动后自动拉起本地 gemini-web-bridge</span>
              </div>
              <Switch size="small" checked={autoStartInput} onChange={onChangeAutoStart} />
            </div>
          </div>
        </div>
      )}
    </Modal>
  );
}

interface ModelsModalProps {
  open: boolean;
  onClose: () => void;
  catalog: GeminiWebCatalog | null;
  filteredModels: GeminiWebModel[];
  modelSearch: string;
  modelFilter: 'all' | 'thinking' | 'multimodal';
  defaultModelInput: string;
  onChangeSearch: (v: string) => void;
  onChangeFilter: (v: 'all' | 'thinking' | 'multimodal') => void;
  onSetDefaultModel: (id: string) => void;
  onPickModelForChat: (id: string) => void;
}

export function GeminiWebModelsModal({
  open,
  onClose,
  catalog,
  filteredModels,
  modelSearch,
  modelFilter,
  defaultModelInput,
  onChangeSearch,
  onChangeFilter,
  onSetDefaultModel,
  onPickModelForChat,
}: ModelsModalProps) {
  return (
    <Modal
      open={open}
      onCancel={onClose}
      footer={null}
      width={860}
      title={`实时可用模型目录 (${catalog?.models.length ?? 0})`}
    >
      <div className="mb-stack-12">
        <FilterBar
          searchValue={modelSearch}
          searchPlaceholder="筛选模型 ID 或名称…"
          onSearchChange={onChangeSearch}
          chips={[
            { key: 'all', label: '全部', count: catalog?.models.length ?? 0 },
            {
              key: 'thinking',
              label: '支持思考',
              count: (catalog?.models || []).filter((m) => m.thinking_levels?.length > 0).length,
            },
            {
              key: 'multimodal',
              label: '多模态',
              count: (catalog?.models || []).filter((m) => (m.input_modalities?.length ?? 0) > 1).length,
            },
          ]}
          activeChip={modelFilter}
          onChipChange={(k) => onChangeFilter(k as 'all' | 'thinking' | 'multimodal')}
          hasActiveFilter={modelFilter !== 'all' || Boolean(modelSearch.trim())}
          onClear={() => {
            onChangeFilter('all');
            onChangeSearch('');
          }}
          resultCount={filteredModels.length}
          resultUnit="个模型"
        />
        <Table
          size="small"
          rowKey="id"
          pagination={false}
          dataSource={filteredModels}
          locale={{ emptyText: '暂无可用模型，请先连接 Chrome 插件或启动边车' }}
          columns={[
            {
              title: '模型 ID',
              dataIndex: 'id',
              key: 'id',
              render: (id: string) => <CopyText text={id} mono />,
            },
            { title: '显示名称', dataIndex: 'display_name', key: 'display_name' },
            {
              title: '思考强度',
              dataIndex: 'thinking_levels',
              key: 'thinking_levels',
              render: (levels: string[]) =>
                levels?.length ? (
                  <div className="mb-row-wrap">
                    {levels.map((l) => (
                      <StatusChip key={l} tone="neutral">
                        {l}
                      </StatusChip>
                    ))}
                  </div>
                ) : (
                  <span className="mb-muted">-</span>
                ),
            },
            {
              title: '上下文',
              dataIndex: 'context_window',
              key: 'context_window',
              render: (v: number | null) => (v ? v.toLocaleString() : '默认'),
            },
            {
              title: '操作',
              key: 'actions',
              render: (_: unknown, row: GeminiWebModel) => {
                const isDef = defaultModelInput === row.id;
                return (
                  <div className="mb-row">
                    <Button
                      size="small"
                      type="text"
                      icon={isDef ? <CheckOutlined /> : undefined}
                      disabled={isDef}
                      onClick={() => onSetDefaultModel(row.id)}
                    >
                      {isDef ? '当前默认' : '设为默认'}
                    </Button>
                    <Button
                      size="small"
                      type="link"
                      onClick={() => {
                        onPickModelForChat(row.id);
                        onClose();
                      }}
                    >
                      去对话
                    </Button>
                  </div>
                );
              },
            },
          ]}
        />
      </div>
    </Modal>
  );
}
