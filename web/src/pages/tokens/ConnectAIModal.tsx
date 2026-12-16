import React, { useState } from 'react';
import {
  Button,
  Card,
  Col,
  Collapse,
  Input,
  InputNumber,
  Modal,
  Row,
  Select,
  Space,
  Steps,
  message,
} from 'antd';
import { CheckCircleOutlined, CopyOutlined, StopOutlined } from '@ant-design/icons';
import { PolicyProfile, WorkspaceItem, apiFetch } from '../../api';
import { CodeBlock } from '../../components/ui';
import { useNavigation } from '../../utils/navigation';
import { CLIENT_OPTIONS, ClientKind, getClientMeta } from './exportHelpers';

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

export const ConnectAIModal: React.FC<ConnectAIModalProps> = ({
  open,
  workspaces,
  onCancel,
  onCreated,
}) => {
  const { status, setGlobalWriteMode } = useNavigation();
  const [step, setStep] = useState(0);
  const [clientKind, setClientKind] = useState<ClientKind>('cursor');
  const [name, setName] = useState('Cursor · 我的电脑');
  const [policyId, setPolicyId] = useState('low');
  const [selectedFolders, setSelectedFolders] = useState<string[]>([]);
  const [expiresDays, setExpiresDays] = useState<number | null>(null);
  const [ipWhitelist, setIpWhitelist] = useState<string[]>([]);
  const [redirectUris, setRedirectUris] = useState<string[]>([]);
  const [submitting, setSubmitting] = useState(false);

  const [createdSecret, setCreatedSecret] = useState<{
    name: string;
    isOAuth: boolean;
    secret: string;
    clientId?: string;
  } | null>(null);

  const resetAndClose = () => {
    setStep(0);
    setClientKind('cursor');
    setName('Cursor · 我的电脑');
    setPolicyId('low');
    setSelectedFolders([]);
    setExpiresDays(null);
    setIpWhitelist([]);
    setRedirectUris([]);
    setCreatedSecret(null);
    onCancel();
  };

  const handleSelectClient = (kind: ClientKind) => {
    setClientKind(kind);
    setName(getClientMeta(kind).defaultConnName);
  };

  const handleCreate = async () => {
    if (!name.trim()) {
      message.warning('请输入连接名称');
      return;
    }
    setSubmitting(true);
    try {
      // 如果用户选择了「可修改」或「完全控制」，自动打开总开关并告知
      if ((policyId === 'medium' || policyId === 'full') && status?.mode !== 'readwrite') {
        await setGlobalWriteMode('readwrite');
      }

      if (clientKind === 'gemini_web') {
        const res = await apiFetch<{
          name: string;
          client_id: string;
          client_secret: string;
        }>('/api/admin/oauth-clients', {
          method: 'POST',
          body: JSON.stringify({
            name: name.trim(),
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
    } catch (e: any) {
      message.error(e.message);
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
      <Space direction="vertical" size={20} style={{ width: '100%' }}>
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
          <Space direction="vertical" size={16} style={{ width: '100%' }}>
            <Row gutter={[12, 12]}>
              {CLIENT_OPTIONS.map((c) => {
                const active = clientKind === c.key;
                return (
                  <Col xs={24} sm={12} key={c.key}>
                    <Card
                      size="small"
                      className="clickable-card"
                      onClick={() => handleSelectClient(c.key)}
                      style={{
                        borderColor: active ? 'var(--color-primary)' : undefined,
                        background: active ? 'var(--color-primary-bg)' : undefined,
                      }}
                    >
                      <div className="text-14 fw-600 text-primary">{c.name}</div>
                      <div className="text-12 text-secondary" style={{ marginTop: 4 }}>
                        {c.desc}
                      </div>
                    </Card>
                  </Col>
                );
              })}
            </Row>

            <div>
              <div className="text-13 fw-500 text-primary" style={{ marginBottom: 6 }}>
                连接名称
              </div>
              <Input
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="例如 Cursor · 我的电脑"
              />
              <div className="text-12 text-secondary" style={{ marginTop: 4 }}>
                方便在活动记录里分辨是哪个 AI 做的操作
              </div>
            </div>

            <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
              <Button onClick={resetAndClose}>取消</Button>
              <Button type="primary" onClick={() => setStep(1)}>
                下一步
              </Button>
            </div>
          </Space>
        )}

        {step === 1 && (
          <Space direction="vertical" size={16} style={{ width: '100%' }}>
            <Row gutter={[12, 12]}>
              {LEVEL_CARDS.map((card) => {
                const active = policyId === card.id;
                return (
                  <Col xs={24} sm={8} key={card.id}>
                    <Card
                      size="small"
                      className="clickable-card"
                      onClick={() => setPolicyId(card.id)}
                      style={{
                        height: '100%',
                        borderColor: active ? 'var(--color-primary)' : undefined,
                        background: active ? 'var(--color-primary-bg)' : undefined,
                      }}
                    >
                      <div className="text-14 fw-600 text-primary" style={{ marginBottom: 8 }}>
                        {card.title}
                      </div>
                      <Space direction="vertical" size={4} style={{ width: '100%' }}>
                        {card.can.map((item) => (
                          <div key={item} className="text-12 text-primary">
                            <CheckCircleOutlined className="text-success" /> {item}
                          </div>
                        ))}
                        {card.cannot.map((item) => (
                          <div key={item} className="text-12 text-secondary">
                            <StopOutlined className="text-tertiary" /> {item}
                          </div>
                        ))}
                      </Space>
                    </Card>
                  </Col>
                );
              })}
            </Row>

            {(policyId === 'medium' || policyId === 'full') && status?.mode !== 'readwrite' && (
              <div className="surface-warn text-12 text-primary">
                提示：创建后会自动为你打开侧栏底部的「允许 AI 修改」总开关，以便 AI 修改标记为可修改的文件夹。
              </div>
            )}

            <div>
              <div className="text-13 fw-500 text-primary" style={{ marginBottom: 6 }}>
                允许访问的项目文件夹
              </div>
              <Select
                mode="multiple"
                style={{ width: '100%' }}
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
              items={[
                {
                  key: 'adv',
                  label: '高级选项（有效期与访问限制）',
                  children: (
                    <Space direction="vertical" size={12} style={{ width: '100%' }}>
                      {clientKind !== 'gemini_web' ? (
                        <>
                          <div>
                            <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                              有效天数（留空表示永不过期）
                            </div>
                            <InputNumber
                              min={1}
                              max={3650}
                              style={{ width: '100%' }}
                              value={expiresDays}
                              onChange={setExpiresDays}
                              placeholder="永不过期"
                            />
                          </div>
                          <div>
                            <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                              IP 访问限制（留空不限）
                            </div>
                            <Select
                              mode="tags"
                              style={{ width: '100%' }}
                              value={ipWhitelist}
                              onChange={setIpWhitelist}
                              placeholder="例如 127.0.0.1，回车添加"
                            />
                          </div>
                        </>
                      ) : (
                        <div>
                          <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                            回调地址限制（留空自动允许标准 HTTPS 回调）
                          </div>
                          <Select
                            mode="tags"
                            style={{ width: '100%' }}
                            value={redirectUris}
                            onChange={setRedirectUris}
                            placeholder="留空不限"
                          />
                        </div>
                      )}
                    </Space>
                  ),
                },
              ]}
            />

            <div style={{ display: 'flex', justifyContent: 'space-between' }}>
              <Button onClick={() => setStep(0)}>上一步</Button>
              <Button type="primary" loading={submitting} onClick={handleCreate}>
                创建连接
              </Button>
            </div>
          </Space>
        )}

        {step === 2 && createdSecret && (
          <Space direction="vertical" size={16} style={{ width: '100%' }}>
            <div className="surface-warn text-12 text-primary">
              连接「{createdSecret.name}」已创建。完整密钥仅在此弹窗中突出显示一次，请立即复制保存。
            </div>
            {createdSecret.clientId && (
              <CodeBlock code={createdSecret.clientId} language="text" title="Client ID" />
            )}
            <CodeBlock
              code={createdSecret.secret}
              language="text"
              title={createdSecret.isOAuth ? 'Client Secret' : '连接密钥'}
            />
            {createdSecret.isOAuth && (
              <div className="surface-subtle text-12 text-primary" style={{ lineHeight: 1.7 }}>
                <div className="fw-600" style={{ marginBottom: 4 }}>
                  Gemini 网页版免重复询问设置（推荐）
                </div>
                <div>
                  Gemini 默认会对每个工具弹窗询问；由于你已在本控制台配置好权限策略，建议在 Gemini 网页版中一次性放行：
                  <strong>自定义 → 关联应用 → 点击你的应用 → 将所有权限设置为「始终允许」</strong>。
                  设置后，后续只需在本控制台统一管理权限即可。
                </div>
              </div>
            )}
            <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
              <Button onClick={resetAndClose}>稍后配置</Button>
              <Button type="primary" icon={<CopyOutlined />} onClick={handleCopyAndContinue}>
                复制并继续
              </Button>
            </div>
          </Space>
        )}
      </Space>
    </Modal>
  );
};
