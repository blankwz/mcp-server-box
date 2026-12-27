import type { Dispatch, SetStateAction } from 'react';
import { Button, Card, Col, Input, InputNumber, Row, Space, Switch } from 'antd';
import { BellOutlined, MailOutlined, SaveOutlined, SendOutlined } from '@ant-design/icons';
import styles from '../devPages.module.css';
import type { OpsSmtpView } from './opsTypes';

export interface OpsNotifyTabProps {
  smtpForm: OpsSmtpView;
  setSmtpForm: Dispatch<SetStateAction<OpsSmtpView>>;
  webhookUrl: string;
  setWebhookUrl: Dispatch<SetStateAction<string>>;
  setNotifyDirty: (dirty: boolean) => void;
  savingNotify: boolean;
  testingChannel: string | null;
  onSaveNotify: () => void;
  onTestNotify: (channel: 'email' | 'webhook') => void;
}

export function OpsNotifyTab({
  smtpForm,
  setSmtpForm,
  webhookUrl,
  setWebhookUrl,
  setNotifyDirty,
  savingNotify,
  testingChannel,
  onSaveNotify,
  onTestNotify,
}: OpsNotifyTabProps) {
  return (
    <Row gutter={[16, 16]}>
      <Col xs={24} lg={14}>
        <Card
          size="small"
          title={
            <Space>
              <MailOutlined />
              <span>SMTP 邮件推送（自动渲染 HTML 巡检表格）</span>
            </Space>
          }
          extra={
            <Switch
              checked={smtpForm.enabled}
              onChange={(checked) => {
                setSmtpForm((s) => ({ ...s, enabled: checked }));
                setNotifyDirty(true);
              }}
              checkedChildren="已启用"
              unCheckedChildren="未启用"
            />
          }
        >
          <div className="mb-stack-12">
            <Row gutter={12}>
              <Col span={14}>
                <span className="mb-text-xs mb-muted">SMTP 服务器地址</span>
                <Input
                  placeholder="如 smtp.qq.com / smtp.gmail.com"
                  value={smtpForm.host}
                  onChange={(e) => {
                    setSmtpForm((s) => ({ ...s, host: e.target.value }));
                    setNotifyDirty(true);
                  }}
                />
              </Col>
              <Col span={5}>
                <span className="mb-text-xs mb-muted">端口</span>
                <InputNumber
                  className={styles.fullWidth}
                  min={1}
                  max={65535}
                  value={smtpForm.port}
                  onChange={(v) => {
                    setSmtpForm((s) => ({ ...s, port: Number(v) || 587 }));
                    setNotifyDirty(true);
                  }}
                />
              </Col>
              <Col span={5}>
                <span className="mb-text-xs mb-muted">STARTTLS</span>
                <div className={styles.mt4}>
                  <Switch
                    checked={smtpForm.use_starttls}
                    onChange={(checked) => {
                      setSmtpForm((s) => ({ ...s, use_starttls: checked }));
                      setNotifyDirty(true);
                    }}
                  />
                </div>
              </Col>
            </Row>

            <Row gutter={12}>
              <Col span={12}>
                <span className="mb-text-xs mb-muted">SMTP 用户名</span>
                <Input
                  placeholder="登录账号 / 邮箱"
                  value={smtpForm.username}
                  onChange={(e) => {
                    setSmtpForm((s) => ({ ...s, username: e.target.value }));
                    setNotifyDirty(true);
                  }}
                />
              </Col>
              <Col span={12}>
                <span className="mb-text-xs mb-muted">
                  密码 / 授权码 {smtpForm.has_password ? '（已加密保存）' : ''}
                </span>
                <Input.Password
                  placeholder={smtpForm.has_password ? '留空保持原密码不变' : '请输入授权码或密码'}
                  value={smtpForm.password}
                  onChange={(e) => {
                    setSmtpForm((s) => ({ ...s, password: e.target.value }));
                    setNotifyDirty(true);
                  }}
                />
              </Col>
            </Row>

            <Row gutter={12}>
              <Col span={12}>
                <span className="mb-text-xs mb-muted">发件人邮箱 (From)</span>
                <Input
                  placeholder="留空默认使用用户名"
                  value={smtpForm.from_email}
                  onChange={(e) => {
                    setSmtpForm((s) => ({ ...s, from_email: e.target.value }));
                    setNotifyDirty(true);
                  }}
                />
              </Col>
              <Col span={12}>
                <span className="mb-text-xs mb-muted">默认收件人邮箱 (To)</span>
                <Input
                  placeholder="ops@example.com（多个用逗号分隔）"
                  value={smtpForm.default_to}
                  onChange={(e) => {
                    setSmtpForm((s) => ({ ...s, default_to: e.target.value }));
                    setNotifyDirty(true);
                  }}
                />
              </Col>
            </Row>

            <Space>
              <Button
                type="primary"
                icon={<SaveOutlined />}
                loading={savingNotify}
                onClick={onSaveNotify}
              >
                保存通知配置
              </Button>
              <Button
                icon={<SendOutlined />}
                loading={testingChannel === 'email'}
                onClick={() => onTestNotify('email')}
              >
                发送测试邮件
              </Button>
            </Space>
          </div>
        </Card>
      </Col>

      <Col xs={24} lg={10}>
        <Card
          size="small"
          title={
            <Space>
              <BellOutlined />
              <span>Webhook 推送（飞书 / 钉钉 / 企微 / Slack）</span>
            </Space>
          }
        >
          <div className="mb-stack-12">
            <span className="mb-text-xs mb-muted">
              运维工具箱专用 Webhook URL（留空则自动回退到全局审批 Webhook）
            </span>
            <Input
              placeholder="https://open.feishu.cn/open-apis/bot/v2/hook/..."
              value={webhookUrl}
              onChange={(e) => {
                setWebhookUrl(e.target.value);
                setNotifyDirty(true);
              }}
            />
            <Space>
              <Button icon={<SaveOutlined />} loading={savingNotify} onClick={onSaveNotify}>
                保存
              </Button>
              <Button
                icon={<SendOutlined />}
                loading={testingChannel === 'webhook'}
                onClick={() => onTestNotify('webhook')}
              >
                测试 Webhook
              </Button>
            </Space>
          </div>
        </Card>
      </Col>
    </Row>
  );
}
