import React, { useState } from 'react';
import { Button, Collapse, Form, FormInstance, Input, InputNumber, Select, Tooltip } from 'antd';
import { CheckCircleFilled, ReloadOutlined, UploadOutlined } from '@ant-design/icons';
import { SystemSettings } from '../../api';
import { Banner, Section, StatusChip } from '../../components/ui';
import { DEFAULT_PREVIEW_ICON_URI, PRESET_MCP_ICONS } from '../../utils/mcpIcons';
import styles from './settings.module.css';

export interface GeneralSettingsSectionsProps {
  settings: SystemSettings | null;
  mcpTitle: string;
  mcpIconUrl: string;
  uploadingIcon: boolean;
  iconFileInputRef: React.RefObject<HTMLInputElement>;
  onTitleChange: (v: string) => void;
  onIconUrlChange: (v: string) => void;
  onIconFileSelected: (e: React.ChangeEvent<HTMLInputElement>) => void;
  netForm: FormInstance;
  onNetDirty: () => void;
}

export function GeneralSettingsSections({
  settings,
  mcpTitle,
  mcpIconUrl,
  uploadingIcon,
  iconFileInputRef,
  onTitleChange,
  onIconUrlChange,
  onIconFileSelected,
  netForm,
  onNetDirty,
}: GeneralSettingsSectionsProps) {
  const activePreset = PRESET_MCP_ICONS.find((item) => item.dataUri === mcpIconUrl);
  const previewIconSrc = mcpIconUrl.trim() || DEFAULT_PREVIEW_ICON_URI;
  const isExternalIconUrl =
    mcpIconUrl.trim().startsWith('http://') || mcpIconUrl.trim().startsWith('https://');
  const [netAdvOpen, setNetAdvOpen] = useState(false);
  const ipWhitelistWatch = Form.useWatch('ip_whitelist', netForm) as string[] | undefined;
  const hasIpWhitelist =
    (Array.isArray(ipWhitelistWatch) && ipWhitelistWatch.length > 0) ||
    (Array.isArray(settings?.ip_whitelist) && settings.ip_whitelist.length > 0);

  const hostOptions = (() => {
    const opts: { value: string; label: string }[] = [
      { value: '127.0.0.1', label: '127.0.0.1（仅本机回环，配合内网穿透推荐）' },
    ];
    for (const nic of settings?.lan_interfaces || []) {
      opts.push({
        value: nic.ip,
        label: `${nic.ip}（${nic.interface}${nic.is_private ? ' · 局域网推荐' : ''}）`,
      });
    }
    opts.push({
      value: '0.0.0.0',
      label: '0.0.0.0（监听全部网卡 · 高级选项）',
    });
    const curHost = settings?.host;
    if (curHost && !opts.some((o) => o.value === curHost)) {
      opts.push({ value: curHost, label: `${curHost}（当前配置）` });
    }
    return opts;
  })();

  return (
    <>
      <div id="settings-sec-mcp_identity">
        <Section
          title="MCP 名称与图标"
          description="下发给 MCP 客户端与浏览器标签页的显示名称和图标，保存后对新连接立即生效。"
        >
          <div className={styles.sectionCard}>
            <div className={styles.identityPreview}>
              <img src={previewIconSrc} alt="MCP Icon Preview" className={styles.previewImg} />
              <div className="mb-stack-4" style={{ minWidth: 0 }}>
                <div className="mb-row-wrap">
                  <span className="mb-section-title">{mcpTitle.trim() || 'HomeMcpBox'}</span>
                  <StatusChip tone="accent">MCP 预览</StatusChip>
                </div>
                <div className="mb-text-xs mb-muted">
                  协议标识 <code className="mb-mono">mcp-server-box</code> · 动态图标端点{' '}
                  <code className="mb-mono">/mcp-icon</code> 与{' '}
                  <code className="mb-mono">/favicon.ico</code>
                </div>
              </div>
            </div>

            <div>
              <div className={styles.fieldLabel}>MCP 默认显示名称</div>
              <Input
                allowClear
                maxLength={64}
                showCount
                value={mcpTitle}
                placeholder="留空则使用默认名称（如 HomeMcpBox）"
                onChange={(e) => onTitleChange(e.target.value)}
              />
            </div>

            <div className="mb-stack-12">
              <div className="mb-row-between">
                <span className={styles.fieldLabel}>内置预设图标（点击选用）</span>
                <div className="mb-row">
                  <input
                    ref={iconFileInputRef}
                    type="file"
                    accept="image/png,image/jpeg,image/webp,image/svg+xml,image/x-icon,.ico"
                    className={styles.hiddenInput}
                    onChange={onIconFileSelected}
                  />
                  <Button
                    size="small"
                    icon={<UploadOutlined />}
                    loading={uploadingIcon}
                    onClick={() => iconFileInputRef.current?.click()}
                  >
                    上传自定义图标
                  </Button>
                  <Button
                    size="small"
                    icon={<ReloadOutlined />}
                    disabled={!mcpIconUrl}
                    onClick={() => onIconUrlChange('')}
                  >
                    恢复默认
                  </Button>
                </div>
              </div>

              <div className={styles.presetGrid}>
                {PRESET_MCP_ICONS.map((preset) => {
                  const selected = mcpIconUrl === preset.dataUri;
                  return (
                    <Tooltip key={preset.id} title={preset.desc}>
                      <div
                        role="button"
                        tabIndex={0}
                        onClick={() => onIconUrlChange(preset.dataUri)}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter' || e.key === ' ') {
                            e.preventDefault();
                            onIconUrlChange(preset.dataUri);
                          }
                        }}
                        className={
                          selected
                            ? `${styles.presetCard} ${styles.presetCardActive}`
                            : styles.presetCard
                        }
                      >
                        {selected && <CheckCircleFilled className={styles.presetCheck} />}
                        <img src={preset.dataUri} alt={preset.name} className={styles.presetImg} />
                        <span className="mb-text-xs">{preset.name}</span>
                      </div>
                    </Tooltip>
                  );
                })}
              </div>
            </div>

            <div>
              <div className="mb-row-wrap" style={{ marginBottom: 4 }}>
                <span className={styles.fieldLabel}>自定义图标来源</span>
                {mcpIconUrl && !activePreset && !isExternalIconUrl && (
                  <StatusChip tone="success">已上传自定义图片</StatusChip>
                )}
              </div>
              <Input
                allowClear
                value={isExternalIconUrl ? mcpIconUrl : ''}
                placeholder={
                  activePreset
                    ? `当前使用预设图标：${activePreset.name}（也可直接粘贴 https:// 图片链接）`
                    : mcpIconUrl
                      ? '当前使用已上传的本地图片（也可粘贴 https:// 图片链接覆盖）'
                      : '可选：粘贴 https://… 图标 URL，或点击上方「上传自定义图标」'
                }
                onChange={(e) => onIconUrlChange(e.target.value)}
              />
              <div className="mb-text-xs mb-muted" style={{ marginTop: 4 }}>
                上传图片会自动等比缩放为 128×128 紧凑图标保存至{' '}
                <code className="mb-mono">config.toml</code>。
              </div>
            </div>
          </div>
        </Section>
      </div>

      <div id="settings-sec-network">
        <Section
          title="服务地址"
          description="默认仅监听本机 127.0.0.1；如需供远程或网页版 AI 访问，建议配合内网穿透插件映射为 HTTPS。"
        >
          <div className={styles.sectionCard}>
            {settings?.restart_required && (
              <Banner tone="warning">
                监听地址已修改（<code className="mb-mono">{settings.bind}</code>
                ），需要重启 MCP Box 才能生效。
              </Banner>
            )}

            <Form form={netForm} layout="vertical" onValuesChange={onNetDirty}>
              <Form.Item
                name="host"
                label="监听地址（Host）"
                extra={
                  <span className="mb-text-xs mb-muted">
                    局域网访问建议优先选择具体网卡 IP 并配合下方 IP 白名单。
                  </span>
                }
                rules={[{ required: true, message: '请选择监听地址' }]}
              >
                <Select options={hostOptions} popupMatchSelectWidth={false} />
              </Form.Item>

              <Form.Item
                name="port"
                label="监听端口（1 - 65535）"
                rules={[{ required: true, message: '请输入端口号' }]}
              >
                <InputNumber min={1} max={65535} style={{ width: '100%' }} />
              </Form.Item>

              <div className="mb-row-wrap" style={{ marginBottom: 16 }}>
                <span className="mb-text-xs mb-muted">快捷端口：</span>
                {[8787, 9090, 18787, 28787].map((p) => (
                  <Button
                    key={p}
                    size="small"
                    onClick={() => {
                      netForm.setFieldValue('port', p);
                      onNetDirty();
                    }}
                  >
                    {p}
                  </Button>
                ))}
              </div>

              <Collapse
                size="small"
                activeKey={netAdvOpen || hasIpWhitelist ? ['net-adv'] : []}
                onChange={(keys) =>
                  setNetAdvOpen(Array.isArray(keys) ? keys.includes('net-adv') : keys === 'net-adv')
                }
                items={[
                  {
                    key: 'net-adv',
                    label: hasIpWhitelist
                      ? `高级选项（全局 IP 白名单 · ${(ipWhitelistWatch || settings?.ip_whitelist || []).length} 条）`
                      : '高级选项（全局 IP 白名单）',
                    children: (
                      <Form.Item
                        name="ip_whitelist"
                        label="全局 IP 白名单（可选，保存后立即生效）"
                        extra={
                          <span className="mb-text-xs mb-muted">
                            填入允许连接 MCP 的客户端 IP（如 192.168.1.50），按回车添加；留空不限制。
                          </span>
                        }
                      >
                        <Select
                          mode="tags"
                          tokenSeparators={[',', ' ', '\n']}
                          placeholder="输入允许访问的 IP，回车添加（留空表示不限制）"
                          open={false}
                          suffixIcon={null}
                        />
                      </Form.Item>
                    ),
                  },
                ]}
              />
            </Form>
          </div>
        </Section>
      </div>
    </>
  );
}
