import { useMemo, useState } from 'react';
import { Button, Input, InputNumber, Popconfirm, Select, Switch, Table, Tooltip } from 'antd';
import {
  CheckOutlined,
  CloudServerOutlined,
  DeleteOutlined,
  ImportOutlined,
  PlayCircleOutlined,
  QuestionCircleOutlined,
  SaveOutlined,
  StopOutlined,
  SyncOutlined,
  ToolOutlined,
} from '@ant-design/icons';
import { CopyText, FilterBar, StatusChip } from '../../../components/ui';
import {
  formatAccountUsage,
  THINKING_OPTIONS,
  type BridgeAccountItem,
  type GeminiWebCatalog,
  type GeminiWebModel,
  type GeminiWebStatus,
} from '../geminiWebTypes';
import styles from '../../plugins/pluginWorkbench.module.css';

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

interface SidecarEngineTabProps {
  status: GeminiWebStatus | null;
  sidecarCatalog: GeminiWebCatalog | null;
  accounts: BridgeAccountItem[];
  installing: boolean;
  actionBusy: boolean;
  accountBusy: boolean;
  saving: boolean;
  isDirty: boolean;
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
  cookieInput: string;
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
  onChangeCookieInput: (v: string) => void;
  onInstall: () => void;
  onStart: () => void;
  onStop: () => void;
  onKeepalive: (force: boolean) => void;
  onImportChrome: () => void;
  onImportCdp: () => void;
  onImportCookie: () => void;
  onToggleAccount: (id: string, enabled: boolean) => void;
  onFetchAccountUsage: (id: string) => void;
  onVerifyAccount: (id: string) => void;
  onDeleteAccount: (id: string) => void;
  onGoToSidecarChat: () => void;
  onSaveConfig: () => void;
  onDiscardConfig: () => void;
}

export function SidecarEngineTab({
  status,
  sidecarCatalog,
  accounts,
  installing,
  actionBusy,
  accountBusy,
  saving,
  isDirty,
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
  cookieInput,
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
  onChangeCookieInput,
  onInstall,
  onStart,
  onStop,
  onKeepalive,
  onImportChrome,
  onImportCdp,
  onImportCookie,
  onToggleAccount,
  onFetchAccountUsage,
  onVerifyAccount,
  onDeleteAccount,
  onGoToSidecarChat,
  onSaveConfig,
  onDiscardConfig,
}: SidecarEngineTabProps) {
  const [modelSearch, setModelSearch] = useState('');
  const [modelFilter, setModelFilter] = useState<'all' | 'thinking' | 'multimodal'>('all');

  const sidecarAlive = Boolean(status?.sidecar_reachable || status?.sidecar_running);
  const models = useMemo(() => sidecarCatalog?.models || [], [sidecarCatalog?.models]);

  const filteredModels = useMemo(() => {
    const q = modelSearch.trim().toLowerCase();
    return models.filter((m) => {
      if (modelFilter === 'thinking' && (!m.thinking_levels || m.thinking_levels.length === 0)) {
        return false;
      }
      if (modelFilter === 'multimodal' && (!m.input_modalities || m.input_modalities.length <= 1)) {
        return false;
      }
      if (!q) return true;
      return m.id.toLowerCase().includes(q) || (m.display_name || '').toLowerCase().includes(q);
    });
  }, [models, modelSearch, modelFilter]);

  return (
    <div className="mb-stack-16">
      {/* Process Control & Accounts */}
      <div className={styles.surfaceCard}>
        <div className="mb-row-between">
          <div className="mb-row">
            <CloudServerOutlined className="mb-accent" />
            <span className="mb-fw-600">本地 Go 边车进程与账号池</span>
            <StatusChip tone={status?.sidecar_reachable ? 'success' : 'warning'}>
              {status?.sidecar_reachable
                ? `运行中 · ${status.sidecar_available_models ?? models.length} 模型`
                : status?.sidecar_running
                  ? '进程运行中（待导入账号）'
                  : '未运行'}
            </StatusChip>
          </div>
          <Button size="small" type="link" onClick={onGoToSidecarChat}>
            切到 Go 边车对话 →
          </Button>
        </div>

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
            disabled={!sidecarAlive}
            onClick={onImportChrome}
          >
            从本机 Chrome 导入
          </Button>
          <Button
            size="small"
            icon={<SyncOutlined />}
            loading={accountBusy}
            disabled={!sidecarAlive}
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
              disabled={!sidecarAlive}
            />
          </div>
          <div className={styles.formField}>
            <span className={styles.fieldLabel}>导入操作</span>
            <div>
              <Button
                type="primary"
                size="small"
                icon={<ImportOutlined />}
                loading={accountBusy}
                disabled={!sidecarAlive || !cookieInput.trim()}
                onClick={onImportCookie}
              >
                导入 Cookie
              </Button>
            </div>
          </div>
        </div>

        <Table<BridgeAccountItem>
          size="small"
          rowKey="account_id"
          pagination={false}
          dataSource={accounts}
          locale={{
            emptyText: sidecarAlive
              ? '暂无已导入账号，请点击上方按钮导入'
              : '请先启动本地 Go 边车引擎',
          }}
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
                  <StatusChip tone={v === 'ready' || v === 'available' ? 'success' : 'warning'}>
                    {v}
                  </StatusChip>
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
                    <Button
                      size="small"
                      type="link"
                      danger
                      icon={<DeleteOutlined />}
                      disabled={accountBusy}
                    >
                      删除
                    </Button>
                  </Popconfirm>
                </div>
              ),
            },
          ]}
        />
      </div>

      {/* Sidecar Engine Settings */}
      <div className={styles.surfaceCard}>
        <div className="mb-row-between">
          <span className="mb-fw-600">Go 边车引擎参数</span>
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
              保存配置
            </Button>
          </div>
        </div>

        <div className={styles.formGrid3}>
          <div className={styles.formField}>
            <FieldLabelWithTip
              label="边车监听端口 (127.0.0.1)"
              tip="仅当默认 18007 端口被本机其他程序占用时才需修改，修改后重启边车生效。"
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
              tip="外部 API 或 MCP 未显式传 model 时的兜底模型；留空默认使用 gemini-auto。"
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
              tip="控制支持推理的 Gemini 模型默认思考深度（off~max）。"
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
              label="外部环回地址（留空使用内置边车）"
              tip="若手动在外部启动了独立边车实例可填 http://127.0.0.1:8007/v1；留空由 mcp-server-box 自动托管。"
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
              tip="如 gemini-web-bridge.exe 位于非默认目录，填写其完整路径即可。"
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
              tip="用于过滤超过指定窗口的模型或限制外部上报的最大上下文。"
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
              tip="从 CDP 导入或定时保活刷新 Cookie 时使用，需 Chrome 启动 --remote-debugging-port=9222。"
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
              tip="Deep Research 或长代码输出建议调大到 300~600 秒。"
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
              <span className={styles.toggleCardTitle}>增量会话续传 (GEMINI_CONTINUE_SESSION)</span>
              <span className={styles.toggleCardDesc}>多轮对话复用网页端上下文，减少重复传输</span>
            </div>
            <Switch
              size="small"
              checked={continueSessionInput}
              onChange={onChangeContinueSession}
            />
          </div>
          <div className={styles.toggleCard}>
            <div className={styles.toggleCardText}>
              <span className={styles.toggleCardTitle}>随 mcp-server-box 自动启动边车</span>
              <span className={styles.toggleCardDesc}>
                长期把 Go 边车通过 To-API 接给 Magpie 时推荐开启
              </span>
            </div>
            <Switch size="small" checked={autoStartInput} onChange={onChangeAutoStart} />
          </div>
        </div>
      </div>

      {/* Live Sidecar Model Catalog */}
      <div className={styles.surfaceCard}>
        <div className="mb-row-between">
          <span className="mb-fw-600">Go 边车实时模型目录 ({models.length})</span>
          <span className="mb-text-xs mb-muted">
            点击任意模型 ID 可一键复制，直接用于 Magpie 路由规则
          </span>
        </div>
        <FilterBar
          searchValue={modelSearch}
          searchPlaceholder="筛选模型 ID 或名称…"
          onSearchChange={setModelSearch}
          chips={[
            { key: 'all', label: '全部', count: models.length },
            {
              key: 'thinking',
              label: '支持思考',
              count: models.filter((m) => m.thinking_levels?.length > 0).length,
            },
            {
              key: 'multimodal',
              label: '多模态',
              count: models.filter((m) => (m.input_modalities?.length ?? 0) > 1).length,
            },
          ]}
          activeChip={modelFilter}
          onChipChange={(k) => setModelFilter(k as 'all' | 'thinking' | 'multimodal')}
          hasActiveFilter={modelFilter !== 'all' || Boolean(modelSearch.trim())}
          onClear={() => {
            setModelFilter('all');
            setModelSearch('');
          }}
          resultCount={filteredModels.length}
          resultUnit="个模型"
        />
        <Table<GeminiWebModel>
          size="small"
          rowKey="id"
          pagination={false}
          dataSource={filteredModels}
          locale={{ emptyText: '暂无可用边车模型，请先启动边车并导入至少 1 个账号' }}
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
              width: 110,
              render: (_, row) => {
                const isDef = defaultModelInput === row.id;
                return (
                  <Button
                    size="small"
                    type="text"
                    icon={isDef ? <CheckOutlined /> : undefined}
                    disabled={isDef}
                    onClick={() => onChangeDefaultModel(row.id)}
                  >
                    {isDef ? '当前默认' : '设为默认'}
                  </Button>
                );
              },
            },
          ]}
        />
      </div>
    </div>
  );
}
