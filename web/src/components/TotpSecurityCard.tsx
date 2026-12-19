import React, { useCallback, useEffect, useState } from 'react';
import { Button, Card, Input, Modal, Space, Tag, Typography, message } from 'antd';
import { LockOutlined, SafetyCertificateOutlined } from '@ant-design/icons';
import { apiFetch } from '../api';

export const TotpSecurityCard: React.FC = () => {
  const [totpEnabled, setTotpEnabled] = useState(false);
  const [kdfLabel, setKdfLabel] = useState('PBKDF2-HMAC-SHA256 (600k)');
  const [setupOpen, setSetupOpen] = useState(false);
  const [secret, setSecret] = useState('');
  const [otpUri, setOtpUri] = useState('');
  const [verifyCode, setVerifyCode] = useState('');
  const [submitting, setSubmitting] = useState(false);

  const [disableOpen, setDisableOpen] = useState(false);
  const [disablePw, setDisablePw] = useState('');
  const [disableCode, setDisableCode] = useState('');

  const load = useCallback(async () => {
    try {
      const res = await apiFetch<{ totp_enabled: boolean; password_kdf: string }>(
        '/api/admin/account/totp/status'
      );
      setTotpEnabled(!!res.totp_enabled);
      if (res.password_kdf) setKdfLabel(res.password_kdf);
    } catch {
      // ignore
    }
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  const startSetup = async () => {
    try {
      const res = await apiFetch<{ secret: string; otpauth_uri: string }>(
        '/api/admin/account/totp/setup',
        { method: 'POST' }
      );
      setSecret(res.secret);
      setOtpUri(res.otpauth_uri);
      setVerifyCode('');
      setSetupOpen(true);
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const confirmEnable = async () => {
    setSubmitting(true);
    try {
      await apiFetch('/api/admin/account/totp/enable', {
        method: 'POST',
        body: JSON.stringify({ secret, code: verifyCode.trim() }),
      });
      message.success('TOTP 双因素认证已启用（密钥已加密落盘）');
      setSetupOpen(false);
      load();
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setSubmitting(false);
    }
  };

  const confirmDisable = async () => {
    setSubmitting(true);
    try {
      await apiFetch('/api/admin/account/totp/disable', {
        method: 'POST',
        body: JSON.stringify({ password: disablePw, code: disableCode.trim() }),
      });
      message.success('已停用 TOTP 双因素认证');
      setDisableOpen(false);
      setDisablePw('');
      setDisableCode('');
      load();
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <>
      <Card
        size="small"
        style={{ maxWidth: 460, marginTop: 16 }}
        title={
          <Space size={6}>
            <SafetyCertificateOutlined />
            <span>账号加密强度与双因素认证 (TOTP 2FA)</span>
          </Space>
        }
      >
        <Space direction="vertical" size={10} style={{ width: '100%' }}>
          <Space size={8} wrap>
            <span className="text-12 text-secondary">密码哈希算法：</span>
            <Tag color="geekblue">{kdfLabel}</Tag>
          </Space>
          <Space size={8} wrap>
            <span className="text-12 text-secondary">防爆破保护：</span>
            <Tag color="green">同 IP 连续失败 5 次自动锁定 15 分钟</Tag>
          </Space>
          <Space size={8} wrap align="center">
            <span className="text-12 text-secondary">TOTP 2FA：</span>
            <Tag color={totpEnabled ? 'green' : 'default'}>
              {totpEnabled ? '已启用（登录需 6 位动态码）' : '未启用'}
            </Tag>
            {totpEnabled ? (
              <Button size="small" danger onClick={() => setDisableOpen(true)}>
                停用 2FA
              </Button>
            ) : (
              <Button size="small" type="primary" onClick={startSetup}>
                开启 2FA
              </Button>
            )}
          </Space>
        </Space>
      </Card>

      <Modal
        title="开启 TOTP 双因素认证 (Authenticator)"
        open={setupOpen}
        onCancel={() => setSetupOpen(false)}
        onOk={confirmEnable}
        confirmLoading={submitting}
        okText="验证并启用"
      >
        <Space direction="vertical" size={12} style={{ width: '100%' }}>
          <div className="text-12 text-secondary">
            在 Google Authenticator / 1Password / Microsoft Authenticator 中选择「输入设置密钥」，填入下方 Base32 密钥（或复制 otpauth URI）：
          </div>
          <div>
            <div className="text-12 text-secondary">Base32 密钥：</div>
            <Typography.Text code copyable style={{ fontSize: 14 }}>
              {secret}
            </Typography.Text>
          </div>
          <div>
            <div className="text-12 text-secondary">otpauth URI：</div>
            <Typography.Text code copyable style={{ fontSize: 11, wordBreak: 'break-all' }}>
              {otpUri}
            </Typography.Text>
          </div>
          <Input
            prefix={<LockOutlined />}
            placeholder="输入 App 显示的 6 位动态验证码"
            value={verifyCode}
            onChange={(e) => setVerifyCode(e.target.value)}
            maxLength={8}
          />
        </Space>
      </Modal>

      <Modal
        title="停用 TOTP 双因素认证"
        open={disableOpen}
        onCancel={() => setDisableOpen(false)}
        onOk={confirmDisable}
        confirmLoading={submitting}
        okButtonProps={{ danger: true }}
        okText="确认停用"
      >
        <Space direction="vertical" size={10} style={{ width: '100%' }}>
          <Input.Password
            placeholder="当前管理员密码"
            value={disablePw}
            onChange={(e) => setDisablePw(e.target.value)}
          />
          <Input
            placeholder="当前 6 位 TOTP 验证码"
            value={disableCode}
            onChange={(e) => setDisableCode(e.target.value)}
            maxLength={8}
          />
        </Space>
      </Modal>
    </>
  );
};
