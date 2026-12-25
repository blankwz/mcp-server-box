import { useState } from 'react';
import {
  Button,
  Checkbox,
  Collapse,
  Input,
  InputNumber,
  Modal,
  Segmented,
  Select,
  Steps,
  Switch,
  message,
} from 'antd';
import {
  CheckCircleOutlined,
  CopyOutlined,
  KeyOutlined,
  LinkOutlined,
  StopOutlined,
} from '@ant-design/icons';
import { PolicyProfile, WorkspaceItem, apiFetch } from '../../api';
import { Banner, CodeBlock } from '../../components/ui';
import { useNavigation } from '../../utils/navigation';
import styles from './tokens.module.css';

const LEVEL_CARDS = [
  {
    id: 'low',
    title: '只看',
    can: ['读取项目文件和图片', '全文搜索代码与大纲', '排查端口、日志与系统状态'],
    cannot: ['不能修改或删除任何文件', '不能运行命令或脚本', '不能操作桌面'],
  },
  {
    id: 'medium',
    title: '可修改',
    can: ['包含「只看」的全部能力', '修改「可修改」文件夹中的代码', '每次改动自动留档，随时撤销'],
    cannot: ['不能改只读文件夹', '不能运行未允许的危险命令', '不能使用桌面控制'],
  },
  {
    id: 'full',
    title: '完全控制',
    can: ['包含「可修改」的全部能力', '运行允许列表中的命令与终端', '启动后台程序与桌面截屏'],
    cannot: ['仍受高危命令拦截保护', '仍受全局「暂停所有 AI」约束', '不可绕过文件夹边界'],
  },
];

type AuthPath = 'callback' | 'credential';
type CredentialType = 'bearer' | 'oauth';

export interface ConnectAIModalProps {
  open: boolean;
  policies: PolicyProfile[];
  workspaces: WorkspaceItem[];
  onCancel: () => void;
  onCreated: (createdName: string, isOAuth: boolean) => void;
}

export function ConnectAIModal({
  open,
  workspaces,
  onCancel,
  onCreated,
}: ConnectAIModalProps) {
  const { status, setGlobalWriteMode } = useNavigation();
  const [step, setStep] = useState(0);
  const [authPath, setAuthPath] = useState<AuthPath>('callback');
  const [credType, setCredType] = useState<CredentialType>('bearer');
  const [name, setName] = useState('我的 AI 助手');
  const [appName, setAppName] = useState('');
  const [account, setAccount] = useState('');
  const [policyId, setPolicyId] = useState('low');
  const [selectedFolders, setSelectedFolders] = useState<string[]>([]);
  const [expiresDays, setExpiresDays] = useState<number | null>(null);
  const [ipWhitelist, setIpWhitelist] = useState<string[]>([]);
  const [redirectUris, setRedirectUris] = useState<string[]>([]);
  const [autoApprove, setAutoApprove] = useState(true);
  const [advOpen, setAdvOpen] = useState(false);
  const [submitting, setSubmitting] = useState(false);

  const origin =
    typeof window !== 'undefined' && window.location.origin && window.location.origin !== 'null'
      ? window.location.origin
      : 'http://127.0.0.1:8787';
  const directMcpUrl = status?.tunnel?.public_url
    ? `${status.tunnel.public_url.replace(/\/+$/, '')}/mcp`
    : `${origin}/mcp`;
  const tokenEndpointUrl = status?.tunnel?.public_url
    ? `${status.tunnel.public_url.replace(/\/+$/, '')}/oauth/token`
    : `${origin}/oauth/token`;

  const hasNonDefaultAdv =
    expiresDays != null || ipWhitelist.length > 0 || redirectUris.length > 0 || !autoApprove;

  const [createdSecret, setCreatedSecret] = useState<{
    name: string;
    isOAuth: boolean;
    secret: string;
    clientId?: string;
    autoApprove?: boolean;
  } | null>(null);

  const resetAndClose = () => {
    setStep(0);
    setAuthPath('callback');
    setCredType('bearer');
    setName('我的 AI 助手');
    setAppName('');
    setAccount('');
    setPolicyId('low');
    setSelectedFolders([]);
    setExpiresDays(null);
    setIpWhitelist([]);
    setRedirectUris([]);
    setAutoApprove(true);
    setAdvOpen(false);
    setCreatedSecret(null);
    onCancel();
  };

  const handleCopyText = async (text: string, label: string) => {
    try {
      await navigator.clipboard.writeText(text);
      message.success(`已复制${label}`);
    } catch {
      message.error('复制失败');
    }
  };

  const handleCreate = async () => {
    if (!name.trim()) {
      message.warning('请输入授权名称');
      return;
    }
    setSubmitting(true);
    try {
      if ((policyId === 'medium' || policyId === 'full') && status?.mode !== 'readwrite') {
        await setGlobalWriteMode('readwrite');
      }
      if (credType === 'oauth') {
        const res = await apiFetch<{
          client_id: string;
          client_secret: string;
          name: string;
          auto_approve?: boolean;
        }>('/api/admin/oauth-clients', {
          method: 'POST',
          body: JSON.stringify({
            name: name.trim(),
            app_name: appName.trim(),
            account: account.trim(),
            default_policy_id: policyId,
            allowed_workspaces: selectedFolders,
            redirect_uris: redirectUris,
            auto_approve: autoApprove,
          }),
        });
        setCreatedSecret({
          name: res.name || name.trim(),
          isOAuth: true,
          secret: res.client_secret,
          clientId: res.client_id,
          autoApprove: res.auto_approve ?? autoApprove,
        });
        onCreated(res.name || name.trim(), true);
      } else {
        const res = await apiFetch<{ token: string; name: string }>('/api/admin/tokens', {
          method: 'POST',
          body: JSON.stringify({
            name: name.trim(),
            app_name: appName.trim(),
            account: account.trim(),
            policy_id: policyId,
            allowed_workspaces: selectedFolders,
            expires_in_days: expiresDays,
            ip_whitelist: ipWhitelist,
          }),
        });
        setCreatedSecret({
          name: res.name || name.trim(),
          isOAuth: false,
          secret: res.token,
        });
        onCreated(res.name || name.trim(), false);
      }
      setStep(2);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '生成凭证失败');
    } finally {
      setSubmitting(false);
    }
  };

  const bearerConfigJson = createdSecret
    ? JSON.stringify(
        {
          mcpServers: {
            'mcp-server-box': {
              url: directMcpUrl,
              headers: {
                Authorization: `Bearer ${createdSecret.secret}`,
              },
            },
          },
        },
        null,
        2
      )
    : '';

  const clientCredentialsCurl = createdSecret?.clientId
    ? `curl -X POST "${tokenEndpointUrl}" \\\n  -d "grant_type=client_credentials" \\\n  -d "client_id=${createdSecret.clientId}" \\\n  -d "client_secret=${createdSecret.secret}"`
    : '';

  return (
    <Modal
      open={open}
      onCancel={resetAndClose}
      footer={null}
      width={680}
      destroyOnClose
      title="新增 AI 授权"
    >
      {authPath === 'credential' && (
        <div className="mb-mb-20">
          <Steps
            size="small"
            current={step}
            items={[
              { title: '选择方式' },
              { title: '设置权限与范围' },
              { title: '复制凭证' },
            ]}
          />
        </div>
      )}

      {step === 0 && (
        <div className="mb-stack-16">
          <div className="mb-text-sm mb-muted">
            按是否有预置凭证自动区分流程：不给凭证走浏览器确认回调；提前生成凭证即可免确认直连。
          </div>

          <div className={styles.optionGrid2}>
            <button
              type="button"
              className={`${styles.optionCard} ${authPath === 'callback' ? styles.optionCardActive : ''}`}
              onClick={() => setAuthPath('callback')}
            >
              <div className="mb-row-between">
                <span className="mb-row">
                  <LinkOutlined />
                  <strong className="mb-text-md">只填地址，浏览器确认授权</strong>
                </span>
                <span className="mb-text-xs mb-accent">推荐</span>
              </div>
              <div className="mb-text-xs mb-muted mb-mt-4">
                无需提前生成密钥。把 MCP 地址填进 AI 客户端（如 Gemini、Claude、Cursor），首次连接会弹出确认页，输入管理员密码并命名即可。
              </div>
            </button>

            <button
              type="button"
              className={`${styles.optionCard} ${authPath === 'credential' ? styles.optionCardActive : ''}`}
              onClick={() => setAuthPath('credential')}
            >
              <div className="mb-row-between">
                <span className="mb-row">
                  <KeyOutlined />
                  <strong className="mb-text-md">提前生成凭证，免确认直连</strong>
                </span>
                <span className="mb-text-xs mb-muted">零回调</span>
              </div>
              <div className="mb-text-xs mb-muted mb-mt-4">
                适合命令行、自动化脚本、不支持浏览器回调的客户端，或希望配置好权限后直接免密接入的场景。
              </div>
            </button>
          </div>

          {authPath === 'callback' ? (
            <div className="mb-stack-12">
              <Banner tone="info">
                <strong>直接在 AI 客户端填入以下 MCP 地址即可：</strong>
                不需要填写 Client ID 或 Secret。客户端会自动发现 OAuth 配置并拉起浏览器确认页；你在确认页输入管理员密码、起个容易辨认的名称并选好权限档位后，列表会自动出现对应卡片。
              </Banner>
              <div>
                <div className={styles.fieldLabel}>MCP 接入地址</div>
                <CodeBlock code={directMcpUrl} />
              </div>
              <div className={styles.modalFooter}>
                <Button onClick={resetAndClose}>关闭</Button>
                <Button
                  type="primary"
                  icon={<CopyOutlined />}
                  onClick={() => void handleCopyText(directMcpUrl, 'MCP 接入地址')}
                >
                  复制地址
                </Button>
              </div>
            </div>
          ) : (
            <div className="mb-stack-12">
              <div>
                <div className={styles.fieldLabel}>凭证类型</div>
                <Segmented
                  block
                  value={credType}
                  onChange={(v) => setCredType(v as CredentialType)}
                  options={[
                    { label: 'Bearer 密钥（直接填 Header，零回调）', value: 'bearer' },
                    { label: 'Client ID + Secret（OAuth 凭证）', value: 'oauth' },
                  ]}
                />
              </div>

              <div className="mb-text-xs mb-muted">
                {credType === 'bearer'
                  ? 'Bearer 密钥最直接：在客户端请求头填入 Authorization: Bearer <密钥>，完全不需要回调。'
                  : 'OAuth 凭证支持两种用法：支持 grant_type=client_credentials 零回调换票，也支持客户端走标准 OAuth 回调时自动免密放行（不再弹窗输管理员密码）。'}
              </div>

              <div className={styles.modalFooter}>
                <Button onClick={resetAndClose}>取消</Button>
                <Button type="primary" onClick={() => setStep(1)}>
                  下一步：设置权限与范围
                </Button>
              </div>
            </div>
          )}
        </div>
      )}

      {step === 1 && (
        <div className="mb-stack-16">
          <div>
            <div className={styles.fieldLabel}>授权名称</div>
            <Input
              className="mb-w-full"
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="例如：MacBook Cursor / 夜间巡检脚本"
            />
          </div>

          <div className={styles.optionGrid2}>
            <div>
              <div className={styles.fieldLabel}>所属应用（选填）</div>
              <Input
                className="mb-w-full"
                value={appName}
                onChange={(e) => setAppName(e.target.value)}
                placeholder="例如：Cursor / Claude / 自建脚本"
              />
            </div>
            <div>
              <div className={styles.fieldLabel}>账号或设备备注（选填）</div>
              <Input
                className="mb-w-full"
                value={account}
                onChange={(e) => setAccount(e.target.value)}
                placeholder="例如：公司 Mac / 个人账号"
              />
            </div>
          </div>

          <div>
            <div className={styles.fieldLabel}>权限档位</div>
            <div className={styles.optionGrid3}>
              {LEVEL_CARDS.map((card) => {
                const active = policyId === card.id;
                return (
                  <button
                    key={card.id}
                    type="button"
                    className={`${styles.optionCard} ${active ? styles.optionCardActive : ''}`}
                    onClick={() => setPolicyId(card.id)}
                  >
                    <div className="mb-row-between mb-mb-8">
                      <strong className="mb-text-md">{card.title}</strong>
                      {card.id === 'low' && <span className="mb-text-xs mb-accent">默认</span>}
                    </div>
                    <div className="mb-stack-4 mb-text-xs">
                      {card.can.map((item) => (
                        <div key={item} className="mb-row">
                          <CheckCircleOutlined className="mb-accent" />
                          <span>{item}</span>
                        </div>
                      ))}
                      {card.cannot.map((item) => (
                        <div key={item} className="mb-row mb-muted">
                          <StopOutlined />
                          <span>{item}</span>
                        </div>
                      ))}
                    </div>
                  </button>
                );
              })}
            </div>
            {(policyId === 'medium' || policyId === 'full') && status?.mode !== 'readwrite' && (
              <div className="mb-mt-8">
                <Banner tone="info">
                  <strong>生成时将自动开启全局可修改模式：</strong>
                  当前全局处于「只读」模式，选择「{policyId === 'medium' ? '可修改' : '完全控制'}」后会自动切到允许写入模式，避免连接后无法改文件。
                </Banner>
              </div>
            )}
          </div>

          <div>
            <div className={styles.fieldLabel}>
              可访问项目（全不选表示允许访问全部已授权项目）
            </div>
            {workspaces.length === 0 ? (
              <div className="mb-text-xs mb-muted">暂无项目，可稍后在「项目」页添加。</div>
            ) : (
              <div className="mb-row-wrap">
                {workspaces.map((w) => {
                  const checked = selectedFolders.includes(w.name);
                  return (
                    <Checkbox
                      key={w.name}
                      checked={checked}
                      onChange={(e) => {
                        if (e.target.checked) {
                          setSelectedFolders((prev) => [...prev, w.name]);
                        } else {
                          setSelectedFolders((prev) => prev.filter((x) => x !== w.name));
                        }
                      }}
                    >
                      {w.name}
                    </Checkbox>
                  );
                })}
              </div>
            )}
          </div>

          <Collapse
            ghost
            activeKey={advOpen ? ['adv'] : []}
            onChange={(keys) => setAdvOpen(Array.isArray(keys) ? keys.includes('adv') : !!keys)}
            items={[
              {
                key: 'adv',
                label: (
                  <span className="mb-text-xs mb-muted">
                    高级选项{hasNonDefaultAdv ? '（已自定义）' : ''}
                  </span>
                ),
                children:
                  credType === 'bearer' ? (
                    <div className="mb-stack-12">
                      <div>
                        <div className={styles.fieldLabel}>有效期（天，留空表示永不过期）</div>
                        <InputNumber
                          className={styles.expiresInput}
                          min={1}
                          max={3650}
                          value={expiresDays}
                          onChange={(v) => setExpiresDays(typeof v === 'number' ? v : null)}
                          placeholder="永不过期"
                        />
                      </div>
                      <div>
                        <div className={styles.fieldLabel}>IP 白名单（选填，回车添加）</div>
                        <Select
                          className="mb-w-full"
                          mode="tags"
                          open={false}
                          suffixIcon={null}
                          value={ipWhitelist}
                          onChange={setIpWhitelist}
                          placeholder="留空不限制来源 IP，例如 127.0.0.1"
                        />
                      </div>
                    </div>
                  ) : (
                    <div className="mb-stack-12">
                      <div className="mb-row-between">
                        <div>
                          <div className="mb-text-sm">免二次密码静默回调</div>
                          <div className="mb-text-xs mb-muted">
                            开启后，客户端走标准 OAuth 回调时直接自动放行（换票阶段仍严格校验 Client Secret）。
                          </div>
                        </div>
                        <Switch checked={autoApprove} onChange={setAutoApprove} />
                      </div>
                      <div>
                        <div className={styles.fieldLabel}>
                          回调地址白名单（选填，留空默认允许 HTTPS 与本机回环地址）
                        </div>
                        <Select
                          className="mb-w-full"
                          mode="tags"
                          open={false}
                          suffixIcon={null}
                          value={redirectUris}
                          onChange={setRedirectUris}
                          placeholder="例如 http://127.0.0.1:8787/callback"
                        />
                      </div>
                    </div>
                  ),
              },
            ]}
          />

          <div className={styles.modalFooterBetween}>
            <Button onClick={() => setStep(0)}>上一步</Button>
            <div className="mb-row">
              <Button onClick={resetAndClose}>取消</Button>
              <Button type="primary" loading={submitting} onClick={() => void handleCreate()}>
                生成凭证
              </Button>
            </div>
          </div>
        </div>
      )}

      {step === 2 && createdSecret && (
        <div className="mb-stack-16">
          <Banner tone="success">
            <strong>已生成「{createdSecret.name}」的凭证：</strong>
            {createdSecret.isOAuth
              ? createdSecret.autoApprove
                ? '已开启免二次密码静默回调，同时也支持 grant_type=client_credentials 零回调直接换票。'
                : '支持 grant_type=client_credentials 零回调换票；若走浏览器回调则仍需输入管理员密码确认。'
              : '将下方 Bearer 密钥配置到客户端请求头即可直连，无需浏览器回调。'}
          </Banner>

          <div>
            <div className={styles.fieldLabel}>MCP 接入地址</div>
            <CodeBlock code={directMcpUrl} />
          </div>

          {createdSecret.isOAuth ? (
            <>
              <div>
                <div className={styles.fieldLabel}>Client ID</div>
                <CodeBlock code={createdSecret.clientId || ''} />
              </div>
              <div>
                <div className={styles.fieldLabel}>Client Secret</div>
                <CodeBlock code={createdSecret.secret} />
              </div>
              <div>
                <div className={styles.fieldLabel}>零回调换票示例（client_credentials）</div>
                <CodeBlock code={clientCredentialsCurl} />
              </div>
            </>
          ) : (
            <>
              <div>
                <div className={styles.fieldLabel}>Bearer 密钥</div>
                <CodeBlock code={createdSecret.secret} />
              </div>
              <div>
                <div className={styles.fieldLabel}>通用 MCP JSON 配置</div>
                <CodeBlock code={bearerConfigJson} />
              </div>
            </>
          )}

          <div className={styles.modalFooter}>
            <Button type="primary" onClick={resetAndClose}>
              完成
            </Button>
          </div>
        </div>
      )}
    </Modal>
  );
}
