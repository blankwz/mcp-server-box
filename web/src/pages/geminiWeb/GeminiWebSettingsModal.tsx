import { Button, Input, InputNumber, Modal, Popconfirm, Select, Switch, Tooltip, message } from 'antd';
import { QuestionCircleOutlined, SaveOutlined } from '@ant-design/icons';
import { CopyText } from '../../components/ui';
import { copyTextToClipboard } from '../../utils/clipboard';
import { THINKING_OPTIONS, type GeminiWebStatus } from './geminiWebTypes';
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
