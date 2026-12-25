import { useCallback, useEffect, useState } from 'react';
import { Button, Input, Modal, QRCode, message } from 'antd';
import { LockOutlined } from '@ant-design/icons';
import { apiFetch } from '../api';
import { CopyText, KeyValueList, StatusChip } from './ui';

export function TotpSecurityCard() {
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
    void load();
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
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '初始化 2FA 失败');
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
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '启用失败');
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
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '停用失败');
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <>
      <div className="mb-subtle-box mb-stack-12">
        <KeyValueList
          columns={1}
          items={[
            {
              key: 'kdf',
              label: '密码哈希算法',
              value: <StatusChip tone="neutral">{kdfLabel}</StatusChip>,
            },
            {
              key: 'lock',
              label: '防爆破保护',
              value: <StatusChip tone="success">同 IP 连续失败 5 次自动锁定 15 分钟</StatusChip>,
            },
            {
              key: 'totp',
              label: '两步验证 (TOTP 2FA)',
              value: (
                <div className="mb-row-wrap">
                  <StatusChip tone={totpEnabled ? 'success' : 'neutral'} dot>
                    {totpEnabled ? '已启用（登录需 6 位动态码）' : '未启用'}
                  </StatusChip>
                  {totpEnabled ? (
                    <Button size="small" danger onClick={() => setDisableOpen(true)}>
                      停用两步验证
                    </Button>
                  ) : (
                    <Button size="small" onClick={() => void startSetup()}>
                      开启两步验证
                    </Button>
                  )}
                </div>
              ),
            },
          ]}
        />
      </div>

      <Modal
        title="开启两步验证 (TOTP Authenticator)"
        open={setupOpen}
        onCancel={() => setSetupOpen(false)}
        onOk={() => void confirmEnable()}
        confirmLoading={submitting}
        okText="验证并启用"
      >
        <div className="mb-stack-12">
          <div className="mb-text-xs mb-muted">
            使用 Google Authenticator / 1Password / Microsoft Authenticator 扫描下方二维码，或手动填入 Base32 密钥：
          </div>
          {otpUri && (
            <div className="mb-row">
              <QRCode value={otpUri} size={160} />
            </div>
          )}
          <div className="mb-stack-4">
            <div className="mb-text-xs mb-muted">Base32 密钥：</div>
            <CopyText text={secret} />
          </div>
          <div className="mb-stack-4">
            <div className="mb-text-xs mb-muted">otpauth URI：</div>
            <CopyText text={otpUri} />
          </div>
          <Input
            prefix={<LockOutlined />}
            placeholder="输入 App 显示的 6 位动态验证码"
            autoComplete="one-time-code"
            inputMode="numeric"
            value={verifyCode}
            onChange={(e) => setVerifyCode(e.target.value)}
            maxLength={8}
          />
        </div>
      </Modal>

      <Modal
        title="停用两步验证 (TOTP)"
        open={disableOpen}
        onCancel={() => setDisableOpen(false)}
        onOk={() => void confirmDisable()}
        confirmLoading={submitting}
        okButtonProps={{ danger: true }}
        okText="确认停用"
      >
        <div className="mb-stack-12">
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
        </div>
      </Modal>
    </>
  );
}
