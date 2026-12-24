import { useState } from 'react';
import { Button, Checkbox, Collapse, Input, InputNumber, Modal, Segmented, Select, Steps, message } from 'antd';
import { CheckCircleOutlined, CopyOutlined, StopOutlined } from '@ant-design/icons';
import { PolicyProfile, WorkspaceItem, apiFetch } from '../../api';
import { Banner, CodeBlock } from '../../components/ui';
import { useNavigation } from '../../utils/navigation';
import { CLIENT_OPTIONS, ClientKind, getClientMeta } from './exportHelpers';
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
  const [clientKind, setClientKind] = useState<ClientKind>('cursor');
  const [otherAuthMode, setOtherAuthMode] = useState<'token' | 'oauth'>('token');
  const [name, setName] = useState('Cursor · 我的电脑');
  const [appName, setAppName] = useState('Cursor');
  const [account, setAccount] = useState('');
  const [policyId, setPolicyId] = useState('low');
  const [selectedFolders, setSelectedFolders] = useState<string[]>([]);
  const [expiresDays, setExpiresDays] = useState<number | null>(null);
  const [ipWhitelist, setIpWhitelist] = useState<string[]>([]);
  const [redirectUris, setRedirectUris] = useState<string[]>([]);
  const [advOpen, setAdvOpen] = useState(false);
  const [manualOAuthCreds, setManualOAuthCreds] = useState(false);
  const [submitting, setSubmitting] = useState(false);

  const origin =
    typeof window !== 'undefined' && window.location.origin && window.location.origin !== 'null'
      ? window.location.origin
      : 'http://127.0.0.1:8787';
  const directMcpUrl = status?.tunnel?.public_url
    ? `${status.tunnel.public_url.replace(/\/+$/, '')}/mcp`
    : `${origin}/mcp`;

  const hasNonDefaultAdv =
    expiresDays != null || ipWhitelist.length > 0 || redirectUris.length > 0;

  const isGeminiDirectCallback = clientKind === 'gemini_web' && !manualOAuthCreds;

  const isOAuthFlow =
    clientKind === 'gemini_web' || (clientKind === 'other' && otherAuthMode === 'oauth');

  const [createdSecret, setCreatedSecret] = useState<{
    name: string;
    isOAuth: boolean;
    secret: string;
    clientId?: string;
  } | null>(null);

  const resetAndClose = () => {
    setStep(0);
    setClientKind('cursor');
    setOtherAuthMode('token');
    setName('Cursor · 我的电脑');
    setAppName('Cursor');
    setAccount('');
    setPolicyId('low');
    setSelectedFolders([]);
    setExpiresDays(null);
    setIpWhitelist([]);
    setRedirectUris([]);
    setAdvOpen(false);
    setManualOAuthCreds(false);
    setCreatedSecret(null);
    onCancel();
  };

  const handleSelectClient = (kind: ClientKind) => {
    setClientKind(kind);
    const meta = getClientMeta(kind);
    setName(meta.defaultConnName);
    setAppName(meta.defaultAppName);
    if (kind !== 'other') {
      setOtherAuthMode('token');
    }
  };

  const handleCreate = async () => {
    if (!name.trim()) {
      message.warning('请输入连接名称');
      return;
    }
    setSubmitting(true);
    try {
      if ((policyId === 'medium' || policyId === 'full') && status?.mode !== 'readwrite') {
        await setGlobalWriteMode('readwrite');
      }

      if (isOAuthFlow) {
        const res = await apiFetch<{
          name: string;
          client_id: string;
          client_secret: string;
        }>('/api/admin/oauth-clients', {
          method: 'POST',
          body: JSON.stringify({
            name: name.trim(),
            app_name: appName.trim(),
            account: account.trim(),
            default_policy_id: policyId,
            allowed_workspaces: selectedFolders,
            redirect_uris: redirectUris,
          }),
        });
        setCreatedSecret({
          name: res.name,
          isOAuth: true,
          clientId: res.client_id,
          secret: res.client_secret,
        });
      } else {
        const res = await apiFetch<{ id: string; token: string }>('/api/admin/tokens', {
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
          name: name.trim(),
          isOAuth: false,
          secret: res.token,
        });
      }
      setStep(2);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '创建失败');
    } finally {
      setSubmitting(false);
    }
  };

  const handleCopyAndContinue = async () => {
    if (!createdSecret) return;
    try {
      await navigator.clipboard.writeText(createdSecret.secret);
      message.success('已复制密钥，请继续完成客户端接入');
    } catch {
      // ignore
    }
    const createdName = createdSecret.name;
    const isOAuth = createdSecret.isOAuth;
    resetAndClose();
    onCreated(createdName, isOAuth);
  };

  return (
    <Modal
      title="连接新的 AI"
      open={open}
      onCancel={resetAndClose}
      width={680}
      footer={null}
      destroyOnClose
    >
      <div className="mb-stack-20">
        <Steps
          size="small"
          current={step}
          items={[
            { title: '选择 AI 应用' },
            { title: '设置允许的操作' },
            { title: '保存密钥并接入' },
          ]}
        />

        {step === 0 && (
          <div className="mb-stack-16">
            <div className={styles.optionGrid2}>
              {CLIENT_OPTIONS.map((c) => {
                const active = clientKind === c.key;
                return (
                  <div
                    key={c.key}
                    className={
                      active
                        ? `${styles.optionCard} ${styles.optionCardActive}`
                        : styles.optionCard
                    }
                    onClick={() => handleSelectClient(c.key)}
                  >
                    <div className="mb-text-md mb-fw-600">{c.name}</div>
                    <div className="mb-text-xs mb-muted">{c.desc}</div>
                  </div>
                );
              })}
            </div>

            {clientKind === 'other' && (
              <div>
                <div className={styles.fieldLabel}>接入协议</div>
                <Segmented
                  size="small"
                  value={otherAuthMode}
                  onChange={(v) => setOtherAuthMode(v as 'token' | 'oauth')}
                  options={[
                    { label: 'Bearer Token（通用 HTTP MCP）', value: 'token' },
                    { label: 'OAuth 2.1（网页端授权）', value: 'oauth' },
                  ]}
                />
              </div>
            )}

            {clientKind === 'gemini_web' && (
              <div className="mb-stack-12">
                <Checkbox
                  checked={manualOAuthCreds}
                  onChange={(e) => setManualOAuthCreds(e.target.checked)}
                >
                  <span className="mb-text-xs">
                    手动生成 Client ID 与 Client Secret（勾选后跳过自动回调注册）
                  </span>
                </Checkbox>

                {!manualOAuthCreds && (
                  <>
                    <Banner tone="info">
                      Gemini 网页版支持 OAuth 2.1 自动回调：直接填入下方 MCP 地址即可添加，无需提前创建或填写 Client ID / Client Secret。授权完成后，连接卡片会自动出现在「连接 AI」列表中。
                    </Banner>
                    <CodeBlock code={directMcpUrl} language="text" title="直接填入 Gemini 网页版的 MCP 地址" />
                  </>
                )}
              </div>
            )}

            {!isGeminiDirectCallback && (
              <>
                <div>
                  <div className={styles.fieldLabel}>卡片名称</div>
                  <Input
                    value={name}
                    onChange={(e) => setName(e.target.value)}
                    placeholder="例如 Cursor · 我的电脑"
                  />
                  <div className="mb-text-xs mb-tertiary">
                    方便在列表和活动记录里分辨是哪个 AI 连接
                  </div>
                </div>

                <div className={styles.optionGrid2}>
                  <div>
                    <div className={styles.fieldLabel}>App 名称（可选）</div>
                    <Input
                      value={appName}
                      onChange={(e) => setAppName(e.target.value)}
                      placeholder="例如 Cherry Studio / Windsurf / Cursor"
                    />
                  </div>
                  <div>
                    <div className={styles.fieldLabel}>账号（可选）</div>
                    <Input
                      value={account}
                      onChange={(e) => setAccount(e.target.value)}
                      placeholder="例如 work@gmail.com 或 个人号"
                    />
                  </div>
                </div>
              </>
            )}

            <div className={styles.modalFooter}>
              <Button onClick={resetAndClose}>{isGeminiDirectCallback ? '关闭' : '取消'}</Button>
              {isGeminiDirectCallback ? (
                <Button
                  type="primary"
                  icon={<CopyOutlined />}
                  onClick={() => {
                    void navigator.clipboard?.writeText(directMcpUrl);
                    message.success('已复制 MCP 地址，请直接在 Gemini 网页版粘贴添加并完成回调授权');
                    resetAndClose();
                  }}
                >
                  复制 MCP 地址并完成
                </Button>
              ) : (
                <Button type="primary" onClick={() => setStep(1)}>
                  下一步
                </Button>
              )}
            </div>
          </div>
        )}

        {step === 1 && (
          <div className="mb-stack-16">
            <div className={styles.optionGrid3}>
              {LEVEL_CARDS.map((card) => {
                const active = policyId === card.id;
                return (
                  <div
                    key={card.id}
                    className={
                      active
                        ? `${styles.optionCard} ${styles.optionCardActive}`
                        : styles.optionCard
                    }
                    onClick={() => setPolicyId(card.id)}
                  >
                    <div className="mb-text-md mb-fw-600">{card.title}</div>
                    <div className="mb-stack-4">
                      {card.can.map((item) => (
                        <div key={item} className="mb-text-xs">
                          <CheckCircleOutlined className="mb-success" /> {item}
                        </div>
                      ))}
                      {card.cannot.map((item) => (
                        <div key={item} className="mb-text-xs mb-muted">
                          <StopOutlined className="mb-tertiary" /> {item}
                        </div>
                      ))}
                    </div>
                  </div>
                );
              })}
            </div>

            {(policyId === 'medium' || policyId === 'full') && status?.mode !== 'readwrite' && (
              <Banner tone="info">
                创建后会自动为你打开侧栏底部的「允许 AI 修改」总开关，以便 AI 修改标记为可修改的文件夹。
              </Banner>
            )}

            <div>
              <div className={styles.fieldLabel}>允许访问的项目文件夹</div>
              <Select
                mode="multiple"
                showSearch
                optionFilterProp="label"
                popupMatchSelectWidth={false}
                className="mb-w-full"
                placeholder="默认可访问全部项目文件夹"
                value={selectedFolders}
                onChange={setSelectedFolders}
                options={workspaces.map((w) => ({
                  value: w.name,
                  label: `${w.name}（${w.permission === 'RW' ? '可修改' : '只读'}）`,
                }))}
              />
            </div>

            <Collapse
              size="small"
              activeKey={advOpen || hasNonDefaultAdv ? ['adv'] : []}
              onChange={(keys) =>
                setAdvOpen(Array.isArray(keys) ? keys.includes('adv') : keys === 'adv')
              }
              items={[
                {
                  key: 'adv',
                  label: '高级选项（有效期与访问限制）',
                  children: (
                    <div className="mb-stack-12">
                      {!isOAuthFlow ? (
                        <>
                          <div>
                            <div className={styles.fieldLabel}>有效天数（留空表示永不过期）</div>
                            <InputNumber
                              min={1}
                              max={3650}
                              className="mb-w-full"
                              value={expiresDays}
                              onChange={setExpiresDays}
                              placeholder="永不过期"
                            />
                          </div>
                          <div>
                            <div className={styles.fieldLabel}>IP 访问限制（留空不限）</div>
                            <Select
                              mode="tags"
                              open={false}
                              suffixIcon={null}
                              className="mb-w-full"
                              value={ipWhitelist}
                              onChange={setIpWhitelist}
                              placeholder="例如 127.0.0.1，回车添加"
                            />
                          </div>
                        </>
                      ) : (
                        <div>
                          <div className={styles.fieldLabel}>
                            回调地址限制（留空自动允许标准 HTTPS 回调）
                          </div>
                          <Select
                            mode="tags"
                            open={false}
                            suffixIcon={null}
                            className="mb-w-full"
                            value={redirectUris}
                            onChange={setRedirectUris}
                            placeholder="留空不限"
                          />
                        </div>
                      )}
                    </div>
                  ),
                },
              ]}
            />

            <div className={styles.modalFooterBetween}>
              <Button onClick={() => setStep(0)}>上一步</Button>
              <Button type="primary" loading={submitting} onClick={() => void handleCreate()}>
                创建连接
              </Button>
            </div>
          </div>
        )}

        {step === 2 && createdSecret && (
          <div className="mb-stack-16">
            <Banner tone="warning">
              连接「{createdSecret.name}」已创建。完整密钥仅在此弹窗中显示一次，请立即复制保存。
            </Banner>

            {createdSecret.clientId && (
              <CodeBlock code={createdSecret.clientId} language="text" title="Client ID" />
            )}

            <CodeBlock
              code={createdSecret.secret}
              language="text"
              title={createdSecret.isOAuth ? 'Client Secret' : '连接密钥'}
            />

            {createdSecret.isOAuth && (
              <Banner tone="info">
                Gemini 网页版建议在 <strong>自定义 → 关联应用 → 点击你的应用</strong> 中将所有权限设为「始终允许」，避免每次工具调用重复弹窗。
              </Banner>
            )}

            <div className={styles.modalFooter}>
              <Button onClick={resetAndClose}>稍后配置</Button>
              <Button
                type="primary"
                icon={<CopyOutlined />}
                onClick={() => void handleCopyAndContinue()}
              >
                复制并继续
              </Button>
            </div>
          </div>
        )}
      </div>
    </Modal>
  );
}
