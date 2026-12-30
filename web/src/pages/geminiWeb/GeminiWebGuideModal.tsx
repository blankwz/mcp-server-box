import { useState } from 'react';
import { Button, Modal, Table, Tabs, message } from 'antd';
import { CopyOutlined, DownloadOutlined } from '@ant-design/icons';
import { getAdminToken } from '../../api';
import { CodeBlock, CopyText, StatusChip } from '../../components/ui';
import { copyTextToClipboard } from '../../utils/clipboard';
import type { GeminiWebStatus } from './GeminiWebModals';
import styles from '../plugins/pluginWorkbench.module.css';

interface GuideModalProps {
  open: boolean;
  onClose: () => void;
  defaultTab?: 'compare' | 'extension' | 'sidecar' | 'upstream';
  status: GeminiWebStatus | null;
  bridgePath: string;
}

export async function downloadExtensionZip(): Promise<void> {
  const token = getAdminToken();
  const headers: Record<string, string> = {};
  if (token) headers['x-admin-token'] = token;
  const resp = await fetch('/api/admin/gemini-web/extension/download', {
    method: 'GET',
    headers,
    credentials: 'same-origin',
  });
  if (!resp.ok) {
    throw new Error(`导出失败 (HTTP ${resp.status})`);
  }
  const blob = await resp.blob();
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = 'mcpbox-gemini-web-bridge-extension.zip';
  document.body.appendChild(a);
  a.click();
  a.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 1000);
}

const COMPARE_ROWS = [
  {
    key: 'principle',
    dim: '工作原理',
    ext: '通过内置 Chrome 扩展直接操控你已登录的真实 gemini.google.com 标签页',
    sidecar: '本地 Go 边车模拟 Chrome TLS 指纹并携带 Cookie 直接调用网页私有接口',
  },
  {
    key: 'browser',
    dim: '是否需要开浏览器',
    ext: '需要保持 Chrome 运行且至少打开 1 个 gemini.google.com 标签页',
    sidecar: '不需要开浏览器，后台静默运行，适合常驻服务器/无人值守',
  },
  {
    key: 'stability',
    dim: '风控与失效风险',
    ext: '几乎零风控、天然跟随网页最新模型与登录态，不会因协议加密变更失效',
    sidecar: '依赖 Cookie 有效期和 Google 网页私有协议，协议改版或 Cookie 过期时可能失效',
  },
  {
    key: 'concurrency',
    dim: '多账号与并发',
    ext: '可多开多个 Gemini 标签页并行调度（每个标签页独立会话与模型）',
    sidecar: '原生支持多账号池轮询、额度查询、Gem / Deep Research 与思考强度参数',
  },
  {
    key: 'recommend',
    dim: '推荐场景',
    ext: '个人日常交互、高稳定性使用（默认推荐）',
    sidecar: '外部程序高频 API 调用、多账号负载均衡、后台无人值守任务',
  },
];

export function GeminiWebGuideModal({
  open,
  onClose,
  defaultTab = 'compare',
  status,
  bridgePath,
}: GuideModalProps) {
  const [downloading, setDownloading] = useState(false);

  const handleDownload = async () => {
    setDownloading(true);
    try {
      await downloadExtensionZip();
      message.success('已导出 Chrome 扩展压缩包，解压后在 chrome://extensions/ 加载即可');
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '导出插件失败');
    } finally {
      setDownloading(false);
    }
  };

  const apiBase = `${window.location.origin}${bridgePath}`;
  const curlExample =
    `curl -X POST "${apiBase}/chat/completions" \\\n` +
    `  -H "Content-Type: application/json" \\\n` +
    `  -H "Authorization: Bearer <在左侧「访问令牌」页面创建的 mcp_ 令牌>" \\\n` +
    `  -d '{"model":"gemini-auto","stream":true,"messages":[{"role":"user","content":"你好"}]}'`;

  return (
    <Modal
      open={open}
      onCancel={onClose}
      footer={null}
      width={860}
      title="Gemini Web 逆向桥接 · 使用指南与模式说明"
    >
      <Tabs
        defaultActiveKey={defaultTab}
        items={[
          {
            key: 'compare',
            label: '双模式对比与优缺点',
            children: (
              <div className="mb-stack-12">
                <div className="mb-muted">
                  本页面同时内置两种零 API Key 接入方案：默认推荐「Chrome 插件模式」，遇到需要后台无人值守或多账号轮询时再切「Go 边车模式」。
                </div>
                <Table
                  size="small"
                  pagination={false}
                  rowKey="key"
                  dataSource={COMPARE_ROWS}
                  columns={[
                    { title: '对比维度', dataIndex: 'dim', key: 'dim', width: 130 },
                    {
                      title: (
                        <div className="mb-row">
                          <span>Chrome 插件模式</span>
                          <StatusChip tone="success">默认推荐</StatusChip>
                        </div>
                      ),
                      dataIndex: 'ext',
                      key: 'ext',
                    },
                    {
                      title: 'Go 边车模式',
                      dataIndex: 'sidecar',
                      key: 'sidecar',
                    },
                  ]}
                />
              </div>
            ),
          },
          {
            key: 'extension',
            label: 'Chrome 插件导出与安装',
            children: (
              <div className="mb-stack-16">
                <div className="mb-row-between">
                  <div className="mb-muted">
                    插件源码已直接内嵌在 mcp-server-box 主程序中，点击右侧按钮可随时导出完整 ZIP 安装包。
                  </div>
                  <Button
                    type="primary"
                    size="small"
                    icon={<DownloadOutlined />}
                    loading={downloading}
                    onClick={() => void handleDownload()}
                  >
                    导出 Chrome 插件 (.zip)
                  </Button>
                </div>

                <div className={styles.formGrid2}>
                  <div className={styles.formField}>
                    <span className={styles.fieldLabel}>本机 WebSocket 地址</span>
                    <CopyText
                      text={status?.extension_ws_url || 'ws://127.0.0.1:18787/ws/gemini-web-ext'}
                      mono
                    />
                  </div>
                  <div className={styles.formField}>
                    <span className={styles.fieldLabel}>插件配对 Token</span>
                    <CopyText text={status?.extension_token || ''} mono />
                  </div>
                </div>

                <div className={styles.formField}>
                  <span className={styles.fieldLabel}>安装与配对 5 步走</span>
                  <CodeBlock
                    code={
                      '1. 点击上方「导出 Chrome 插件 (.zip)」并解压到本地任意固定目录（勿删解压后的目录）\n' +
                      '2. 在 Chrome 地址栏打开 chrome://extensions/，开启右上角「开发者模式」\n' +
                      '3. 点击左上角「加载已解压的扩展程序」，选择解压出来的 gemini-web-bridge 文件夹\n' +
                      '4. 点开浏览器右上角扩展弹窗，粘贴上方 WebSocket 地址与配对 Token，点击「保存并连接」\n' +
                      '5. 打开 https://gemini.google.com/app（若此前已打开请按 F5 刷新一次），左侧栏即自动上线'
                    }
                  />
                </div>
              </div>
            ),
          },
          {
            key: 'sidecar',
            label: 'Go 边车依赖与 API / Token',
            children: (
              <div className="mb-stack-16">
                <div className={styles.formField}>
                  <span className={styles.fieldLabel}>1. Go 边车可执行文件（gemini-web-bridge.exe）放在哪里？</span>
                  <CopyText
                    text={
                      status?.bin_path ||
                      'C:\\Users\\<用户名>\\AppData\\Roaming\\mcp-server-box\\bin\\gemini-web-bridge.exe'
                    }
                    mono
                  />
                  <div className="mb-muted">
                    添加方式二选一：① 在本机安装 Go 后，点右上角「账号与引擎」→「编译本地引擎」自动编译并安装到上述路径；② 直接把打包好的 gemini-web-bridge.exe 放到上述路径（或在「设置」中填写「自定义二进制路径」）。
                  </div>
                </div>

                <div className={styles.formField}>
                  <span className={styles.fieldLabel}>2. OpenAI 兼容 API 地址与 Token 获取方式</span>
                  <div className="mb-row-between">
                    <CopyText text={apiBase} mono />
                    <Button
                      size="small"
                      icon={<CopyOutlined />}
                      onClick={() => {
                        void copyTextToClipboard(curlExample).then((ok) => {
                          if (ok) message.success('已复制 cURL 调用示例');
                          else message.error('复制失败，请手动复制');
                        });
                      }}
                    >
                      复制 cURL 示例
                    </Button>
                  </div>
                  <div className="mb-muted">
                    Token 获取方法：前往左侧菜单「访问令牌 (Tokens)」页面 → 新建令牌 → 复制生成的 mcp_ 开头令牌，作为 Bearer Token 填入 Cherry Studio、Cursor、Open WebUI 或脚本中。两种运行模式共用同一个 API 地址。
                  </div>
                  <CodeBlock code={curlExample} language="bash" />
                </div>
              </div>
            ),
          },
          {
            key: 'upstream',
            label: '源码来源与失效更新指引',
            children: (
              <div className="mb-stack-16">
                <div className={styles.formField}>
                  <span className={styles.fieldLabel}>Go 边车协议层上游源码</span>
                  <CopyText text="https://github.com/Mag1cFall/Gemini-Web2API" mono />
                  <div className="mb-muted">
                    仓库内 sidecar/gemini-web-bridge/ 裁剪自 Mag1cFall/Gemini-Web2API，移除了第三方 Web 管理页与 SQLite，仅保留核心协议客户端、账号池、Cookie/CDP 导入与精简本机 JSON 接口。
                  </div>
                </div>

                <div className={styles.formField}>
                  <span className={styles.fieldLabel}>未来失效时去哪里找更新？</span>
                  <CodeBlock
                    code={
                      '1. Go 边车若因 Google 网页私有协议改动失效：\n' +
                      '   - 前往 https://github.com/Mag1cFall/Gemini-Web2API 查看最新 Release / Commits\n' +
                      '   - 重点同步 internal/gemini/ 目录下的协议头、RPC ID（如 jSf9Qc）与 models.go / usage.go\n' +
                      '   - 同步后点击「重新编译引擎」即可生效\n\n' +
                      '2. Chrome 插件若因 Gemini 网页改版导致找不到输入框或模型菜单：\n' +
                      '   - 参考社区项目 Walkoud/gemini-browser-mcp 或 FarisHijazi/gemini-web-api\n' +
                      '   - 在本仓库更新 extensions/gemini-web-bridge/content.js 的 CSS 选择器，并在 chrome://extensions/ 点刷新即可'
                    }
                  />
                </div>
              </div>
            ),
          },
        ]}
      />
    </Modal>
  );
}
