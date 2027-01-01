import { useState } from 'react';
import { Button, Table, Tag, message } from 'antd';
import { SafetyCertificateOutlined } from '@ant-design/icons';
import { apiFetch } from '../../../api';
import { CodeBlock, StatusChip } from '../../../components/ui';
import type { GeminiWebStatus } from '../geminiWebTypes';
import styles from '../../plugins/pluginWorkbench.module.css';

interface DoctorRes {
  ok: boolean;
  live_models?: number;
  unavailable_models?: number;
  error?: string | null;
}

interface GuideAndDoctorTabProps {
  status: GeminiWebStatus | null;
  onRefresh: () => void;
}

const COMPARE_ROWS = [
  {
    key: 'route',
    dim: 'To-API 接入路径',
    ext: '/v1/bridge/chrome（模型：chrome-auto / chrome-tab-*）',
    sidecar: '/v1/bridge/sidecar（模型：gemini-auto / gemini-neon-* 等）',
  },
  {
    key: 'browser',
    dim: '是否需要开浏览器',
    ext: '需要保持 Chrome 运行并打开至少 1 个受支持的 Web AI 标签页',
    sidecar: '免开浏览器，本地 Go 边车常驻后台，适合 7x24 小时无人值守',
  },
  {
    key: 'stability',
    dim: '稳定性与风控',
    ext: '复用真实浏览器会话，天然跟随官网改版，支持多站点 DOM Profile 扩展',
    sidecar: '模拟 TLS 指纹 + Cookie 直连，支持多账号池轮询与思考强度参数',
  },
  {
    key: 'magpie',
    dim: 'Magpie 联动建议',
    ext: '在 Magpie 配为独立 Provider（MCPBox Chrome）或使用聚合地址 /v1/gemini-web',
    sidecar: '开启「随主程序自动启动边车」，在 Magpie 中作为免费主力路由池',
  },
];

export function GuideAndDoctorTab({ status, onRefresh }: GuideAndDoctorTabProps) {
  const [checking, setChecking] = useState(false);
  const [chromeDoc, setChromeDoc] = useState<DoctorRes | null>(null);
  const [sidecarDoc, setSidecarDoc] = useState<DoctorRes | null>(null);

  const runDualDoctor = async () => {
    setChecking(true);
    try {
      const [cRes, sRes] = await Promise.all([
        apiFetch<DoctorRes>('/api/admin/gemini-web/doctor?engine=chrome').catch((e: unknown) => ({
          ok: false,
          error: e instanceof Error ? e.message : '检测失败',
        })),
        apiFetch<DoctorRes>('/api/admin/gemini-web/doctor?engine=sidecar').catch((e: unknown) => ({
          ok: false,
          error: e instanceof Error ? e.message : '检测失败',
        })),
      ]);
      setChromeDoc(cRes);
      setSidecarDoc(sRes);
      if (cRes.ok || sRes.ok) {
        message.success('双引擎连通性体检完成');
      } else {
        message.warning('双引擎当前均未就绪，请查看下方诊断结果');
      }
      onRefresh();
    } finally {
      setChecking(false);
    }
  };

  const origin =
    typeof window !== 'undefined' && window.location.origin
      ? window.location.origin
      : `http://127.0.0.1:${status?.listen_port || '8787'}`;

  return (
    <div className="mb-stack-16">
      <div className={styles.surfaceCard}>
        <div className="mb-row-between">
          <div>
            <div className="mb-fw-600">双引擎连通性体检（Chrome + Go 边车）</div>
            <div className="mb-text-xs mb-muted">
              一次性并行核验两端引擎状态，不受对话工作台当前模式影响。
            </div>
          </div>
          <Button
            type="primary"
            size="small"
            icon={<SafetyCertificateOutlined />}
            loading={checking}
            onClick={() => void runDualDoctor()}
          >
            立即双端体检
          </Button>
        </div>

        {(chromeDoc || sidecarDoc) && (
          <div className={styles.formGrid2}>
            <div className={styles.resultCard}>
              <div className="mb-row-between">
                <span className="mb-fw-600">Chrome 同步控制</span>
                <Tag color={chromeDoc?.ok ? 'green' : 'orange'}>
                  {chromeDoc?.ok ? `健康 · ${chromeDoc.live_models ?? 0} 模型` : '未就绪'}
                </Tag>
              </div>
              <div className="mb-text-xs mb-muted">
                {chromeDoc?.ok
                  ? 'WebSocket 通道与浏览器标签页均正常，可通过 /v1/bridge/chrome 调度。'
                  : chromeDoc?.error || '请确认扩展已配对并打开至少 1 个受支持标签页。'}
              </div>
            </div>

            <div className={styles.resultCard}>
              <div className="mb-row-between">
                <span className="mb-fw-600">Go 边车引擎</span>
                <Tag color={sidecarDoc?.ok ? 'green' : 'orange'}>
                  {sidecarDoc?.ok ? `健康 · ${sidecarDoc.live_models ?? 0} 模型` : '未就绪'}
                </Tag>
              </div>
              <div className="mb-text-xs mb-muted">
                {sidecarDoc?.ok
                  ? 'Go 边车协议与账号凭据均正常，可通过 /v1/bridge/sidecar 调度。'
                  : sidecarDoc?.error || '请前往「Go 边车引擎」页启动边车并导入账号。'}
              </div>
            </div>
          </div>
        )}
      </div>

      <div className={styles.surfaceCard}>
        <span className="mb-fw-600">Magpie 接入速查（3 步）</span>
        <CodeBlock
          code={
            `1. 打开本机 Magpie -> Providers -> 添加 OpenAI Compatible 供应商\n` +
            `2. Base URL 填入：\n` +
            `   - 统一双端（推荐）: ${origin}/v1/gemini-web\n` +
            `   - 仅 Chrome 扩展 : ${origin}/v1/bridge/chrome\n` +
            `   - 仅 Go 边车     : ${origin}/v1/bridge/sidecar\n` +
            `3. API Key 粘贴「To-API 对外网关」里的专属 Key（sk-mcpbox-...），点拉取模型列表即可使用`
          }
        />
      </div>

      <div className={styles.surfaceCard}>
        <span className="mb-fw-600">双引擎能力对比</span>
        <Table
          size="small"
          pagination={false}
          rowKey="key"
          dataSource={COMPARE_ROWS}
          columns={[
            { title: '维度', dataIndex: 'dim', key: 'dim', width: 140 },
            {
              title: (
                <div className="mb-row">
                  <span>Chrome 同步控制</span>
                  <StatusChip tone="success">零风控</StatusChip>
                </div>
              ),
              dataIndex: 'ext',
              key: 'ext',
            },
            { title: 'Go 边车引擎', dataIndex: 'sidecar', key: 'sidecar' },
          ]}
        />
      </div>
    </div>
  );
}
