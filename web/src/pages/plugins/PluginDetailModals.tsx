import { useMemo } from 'react';
import { Button, Input, Modal, Switch, message } from 'antd';
import {
  CloudDownloadOutlined,
  ExportOutlined,
  FolderOpenOutlined,
  FormatPainterOutlined,
  LinkOutlined,
} from '@ant-design/icons';
import { LoadedPlugin, isSafeHttpUrl } from '../../api';
import {
  Banner,
  CopyText,
  DetailDrawer,
  DetailSkeleton,
  EmptyState,
  KeyValueList,
  Section,
  StatusChip,
} from '../../components/ui';
import styles from './plugins.module.css';

export interface PluginDetailTarget {
  spec: string;
  name: string;
  kind: string;
  icon?: string | null;
  summary_zh?: string;
  description?: string;
}

export interface PluginDetailData {
  spec: string;
  installed: boolean;
  plugin?: LoadedPlugin | null;
  version?: string;
  description?: string;
  homepage?: string | null;
  repo_url?: string | null;
  permissions?: string[];
  default_options?: Record<string, unknown>;
  tools?: Array<{ full_name: string; description: string }>;
  readme?: string;
}

export interface LocalMagpieData {
  found: boolean;
  path?: string | null;
  plugins: Array<{ spec: string; off: boolean; options: Record<string, unknown> }>;
}

export interface PluginDetailModalsProps {
  plugins: LoadedPlugin[];
  addOpen: boolean;
  addSpec: string;
  adding: boolean;
  onAddSpecChange: (v: string) => void;
  onCloseAdd: () => void;
  onInstallSpec: (spec: string) => void;
  installingSpec: string | null;
  togglingId: string | null;
  onTogglePlugin: (plugin: LoadedPlugin, next: boolean) => void;
  onOpenPluginPage: (pluginId: string) => void;
  detailTarget: PluginDetailTarget | null;
  detailLoading: boolean;
  detailData: PluginDetailData | null;
  onCloseDetail: () => void;
  localMagpieOpen: boolean;
  localMagpieLoading: boolean;
  localMagpieData: LocalMagpieData | null;
  onCloseLocalMagpie: () => void;
  optionsPlugin: LoadedPlugin | null;
  optionsDraft: string;
  savingOptions: boolean;
  onOptionsDraftChange: (v: string) => void;
  onCloseOptions: () => void;
  onSaveOptions: () => void;
  kindLabel: (kind: string) => string;
}

export function PluginDetailModals({
  plugins,
  addOpen,
  addSpec,
  adding,
  onAddSpecChange,
  onCloseAdd,
  onInstallSpec,
  installingSpec,
  togglingId,
  onTogglePlugin,
  onOpenPluginPage,
  detailTarget,
  detailLoading,
  detailData,
  onCloseDetail,
  localMagpieOpen,
  localMagpieLoading,
  localMagpieData,
  onCloseLocalMagpie,
  optionsPlugin,
  optionsDraft,
  savingOptions,
  onOptionsDraftChange,
  onCloseOptions,
  onSaveOptions,
  kindLabel,
}: PluginDetailModalsProps) {
  const matchedInstalled = detailTarget
    ? plugins.find((p) => p.spec === detailTarget.spec)
    : undefined;

  const optionsJsonValid = useMemo(() => {
    try {
      const parsed = JSON.parse(optionsDraft);
      return Boolean(parsed && typeof parsed === 'object' && !Array.isArray(parsed));
    } catch {
      return false;
    }
  }, [optionsDraft]);

  return (
    <>
      <Modal
        title="添加 Magpie / OpenCode 插件"
        open={addOpen}
        onCancel={onCloseAdd}
        onOk={() => onInstallSpec(addSpec)}
        okText="添加并启用"
        confirmLoading={adding}
      >
        <div className="mb-stack-12">
          <Banner tone="info">
            支持本地插件目录（含 package.json 与 magpie.page / tool hook）、npm 包名或 Git 仓库（github:owner/repo）。
          </Banner>
          <Input
            prefix={<FolderOpenOutlined />}
            placeholder="例如：@magpie-community/page-usage 或 ./my-plugin"
            value={addSpec}
            onChange={(e) => onAddSpecChange(e.target.value)}
            onPressEnter={() => onInstallSpec(addSpec)}
          />
        </div>
      </Modal>

      <DetailDrawer
        open={!!detailTarget}
        onClose={onCloseDetail}
        size="lg"
        title={detailTarget?.name || '插件详情'}
        statusChip={
          detailTarget ? (
            <div className="mb-row">
              <StatusChip tone="accent">{kindLabel(detailTarget.kind)}</StatusChip>
              {detailData?.version && (
                <StatusChip tone="neutral">v{detailData.version}</StatusChip>
              )}
            </div>
          ) : undefined
        }
        headerExtra={
          detailTarget ? (
            matchedInstalled ? (
              <div className="mb-row">
                {matchedInstalled.enabled && (
                  <Button
                    size="small"
                    icon={<ExportOutlined />}
                    onClick={() => {
                      onCloseDetail();
                      onOpenPluginPage(matchedInstalled.id);
                    }}
                  >
                    {matchedInstalled.page ? '打开页面' : '打开工作台'}
                  </Button>
                )}
                <Switch
                  size="small"
                  checked={matchedInstalled.enabled}
                  loading={togglingId === matchedInstalled.id}
                  onChange={(c) => onTogglePlugin(matchedInstalled, c)}
                />
              </div>
            ) : (
              <Button
                size="small"
                type="primary"
                icon={<CloudDownloadOutlined />}
                loading={installingSpec === detailTarget.spec}
                onClick={() => onInstallSpec(detailTarget.spec)}
              >
                安装并启用
              </Button>
            )
          ) : undefined
        }
      >
        {detailTarget && (
          <div className="mb-stack-20">
            <div className="mb-subtle-box">
              <KeyValueList
                columns={1}
                items={[
                  {
                    key: 'spec',
                    label: '包标识',
                    value: detailTarget.spec,
                    mono: true,
                    copyText: detailTarget.spec,
                  },
                  {
                    key: 'desc',
                    label: '简介',
                    value:
                      detailTarget.summary_zh ||
                      detailData?.description ||
                      detailTarget.description ||
                      '暂无',
                  },
                  ...(isSafeHttpUrl(detailData?.homepage) || isSafeHttpUrl(detailData?.repo_url)
                    ? [
                        {
                          key: 'links',
                          label: '外部链接',
                          value: (
                            <div className="mb-row-wrap">
                              {isSafeHttpUrl(detailData?.homepage) && (
                                <a href={detailData!.homepage!} target="_blank" rel="noopener noreferrer">
                                  <LinkOutlined /> 官网主页
                                </a>
                              )}
                              {isSafeHttpUrl(detailData?.repo_url) && (
                                <a href={detailData!.repo_url!} target="_blank" rel="noopener noreferrer">
                                  <LinkOutlined /> GitHub 源码
                                </a>
                              )}
                            </div>
                          ),
                        },
                      ]
                    : []),
                  ...(detailData?.permissions && detailData.permissions.length > 0
                    ? [
                        {
                          key: 'perms',
                          label: '权限声明',
                          value: (
                            <div className="mb-row-wrap">
                              {detailData.permissions.map((perm) => (
                                <StatusChip key={perm} tone="neutral">
                                  {perm}
                                </StatusChip>
                              ))}
                            </div>
                          ),
                        },
                      ]
                    : []),
                  ...(detailData?.tools && detailData.tools.length > 0
                    ? [
                        {
                          key: 'tools',
                          label: '暴露 MCP 工具',
                          value: (
                            <div className="mb-row-wrap">
                              {detailData.tools.map((t) => (
                                <CopyText key={t.full_name} text={t.full_name} mono />
                              ))}
                            </div>
                          ),
                        },
                      ]
                    : []),
                ]}
              />
            </div>

            <Section title="说明文档 (README)">
              <div className={`mb-surface ${styles.readmeSurface}`}>
                {detailLoading ? (
                  <DetailSkeleton />
                ) : detailData?.readme ? (
                  <pre className={styles.readmeBox}>{detailData.readme}</pre>
                ) : (
                  <EmptyState title="该插件暂未提供 README 文档" />
                )}
              </div>
            </Section>
          </div>
        )}
      </DetailDrawer>

      <Modal
        title="从本机 Magpie 导入已安装插件"
        open={localMagpieOpen}
        onCancel={onCloseLocalMagpie}
        footer={null}
        width={600}
      >
        {localMagpieLoading ? (
          <DetailSkeleton />
        ) : !localMagpieData?.found ? (
          <EmptyState
            title="未检测到本机 Magpie 配置"
            description="未在 ~/.config/magpie 或 %APPDATA%\\magpie 中找到 plugins.json。"
          />
        ) : localMagpieData.plugins.length === 0 ? (
          <EmptyState
            title="未发现外部插件"
            description={`已找到 ${localMagpieData.path}，但其中暂无外部插件。`}
          />
        ) : (
          <div className="mb-stack-12">
            <div className="mb-text-xs mb-muted">
              检测到本机 Magpie 插件配置：<code className="mb-mono">{localMagpieData.path}</code>
            </div>
            {localMagpieData.plugins.map((item) => {
              const already = plugins.some((p) => p.spec === item.spec);
              return (
                <div key={item.spec} className={styles.importRow}>
                  <div className="mb-row-wrap">
                    <code className="mb-mono mb-text-xs">{item.spec}</code>
                    {item.off && <StatusChip tone="neutral">Magpie 中已关闭</StatusChip>}
                  </div>
                  {already ? (
                    <StatusChip tone="success">已存在</StatusChip>
                  ) : (
                    <Button
                      size="small"
                      loading={installingSpec === item.spec}
                      onClick={() => onInstallSpec(item.spec)}
                    >
                      导入安装
                    </Button>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </Modal>

      <Modal
        title={optionsPlugin ? `插件选项 (plugins.json) · ${optionsPlugin.name}` : '插件选项'}
        open={!!optionsPlugin}
        onCancel={onCloseOptions}
        onOk={onSaveOptions}
        okText="保存选项"
        okButtonProps={{ disabled: !optionsJsonValid }}
        confirmLoading={savingOptions}
        width={560}
      >
        <div className="mb-stack-8">
          <div className="mb-row-between">
            <div className="mb-text-xs mb-muted">
              对应 <code className="mb-mono">plugins.json</code> 中该插件的{' '}
              <code className="mb-mono">options</code> 对象。
            </div>
            <div className="mb-row">
              <StatusChip tone={optionsJsonValid ? 'success' : 'danger'}>
                {optionsJsonValid ? 'JSON 有效' : '语法错误'}
              </StatusChip>
              <Button
                size="small"
                type="text"
                icon={<FormatPainterOutlined />}
                onClick={() => {
                  try {
                    const parsed = JSON.parse(optionsDraft);
                    onOptionsDraftChange(JSON.stringify(parsed, null, 2));
                  } catch {
                    message.error('JSON 语法错误，无法格式化');
                  }
                }}
              >
                格式化
              </Button>
            </div>
          </div>
          <Input.TextArea
            rows={10}
            value={optionsDraft}
            onChange={(e) => onOptionsDraftChange(e.target.value)}
            className={styles.monoTextarea}
          />
        </div>
      </Modal>
    </>
  );
}
