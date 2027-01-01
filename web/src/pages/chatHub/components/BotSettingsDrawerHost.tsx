import {
  Button,
  Collapse,
  Drawer,
  Input,
  Popconfirm,
  Segmented,
  Switch,
  Tabs,
} from 'antd';
import {
  CheckOutlined,
  CopyOutlined,
  DeleteOutlined,
  PauseCircleOutlined,
  PlusOutlined,
  ReloadOutlined,
  SyncOutlined,
} from '@ant-design/icons';
import { CodeBlock, RelativeTime, StatusChip } from '../../../components/ui';
import { BotEditorDrawerAndModal } from '../../bots/BotEditorDrawerAndModal';
import { BotPatrolAndWorkersSection } from '../../bots/BotPatrolAndWorkersSection';
import {
  CADENCE_OPTIONS,
  SIMPLE_TEMPLATE_COPY,
  type CadenceKey,
} from '../../bots/botFactoryTypes';
import botPageStyles from '../../BotFactoryPage.module.css';
import type { BotFactoryController } from '../hooks/useBotFactoryController';

export interface BotSettingsDrawerHostProps {
  enabled: boolean;
  controller: BotFactoryController;
}

export function BotSettingsDrawerHost({ enabled, controller: b }: BotSettingsDrawerHostProps) {
  if (!enabled) return null;

  const selectedAccount = b.selectedAccount;
  const accountHealth = selectedAccount ? b.computeAccountHealth(selectedAccount) : null;
  const accountHb = accountHealth?.hb || null;
  const accountLastHeartbeat = accountHb?.last_heartbeat_at || null;

  return (
    <>
      <Drawer
        title={`工厂配置 · ${selectedAccount?.name || 'Bot 工厂'}`}
        open={b.settingsOpen}
        onClose={() => b.setSettingsOpen(false)}
        width={560}
        extra={
          <Button
            size="small"
            type="primary"
            icon={<PlusOutlined />}
            onClick={() => {
              b.setCustomWorkspace(b.activeRoomWs);
              b.setCustomOpen(true);
            }}
          >
            新建 Bot
          </Button>
        }
      >
        <Tabs
          activeKey={b.settingsTab === 'diagnostics' ? 'schedule' : b.settingsTab}
          onChange={(k) => b.setSettingsTab(k as 'bots' | 'schedule' | 'cards')}
          items={[
            {
              key: 'bots',
              label: `Bot 管理 (${b.activeAccountBots.length})`,
              children: (
                <div className="mb-stack-16">
                  <div>
                    <div className={botPageStyles.sectionEyebrow}>流程 Bot · 跨项目按需执行</div>
                    <div className={botPageStyles.iosGroup}>
                      {b.workflowTemplates.map((tpl) => {
                        const copy = SIMPLE_TEMPLATE_COPY[tpl.id] || {
                          title: tpl.name,
                          desc: tpl.summary,
                        };
                        const existing = b.primaryTemplateBots.get(tpl.id);
                        const isOn = existing?.status === 'active';
                        return (
                          <div key={tpl.id} className={botPageStyles.iosRow}>
                            <div className={botPageStyles.iosMain}>
                              <div className={botPageStyles.iosTitleLine}>
                                <span className={botPageStyles.iosTitle}>{copy.title}</span>
                                {existing && (
                                  <span className={botPageStyles.monoMuted}>{existing.id}</span>
                                )}
                              </div>
                              <div className={botPageStyles.iosDesc}>{copy.desc}</div>
                            </div>
                            <div className={botPageStyles.iosRight}>
                              {existing && (
                                <Button
                                  size="small"
                                  type="text"
                                  onClick={() => b.setEditingBot({ ...existing })}
                                >
                                  编辑
                                </Button>
                              )}
                              <Switch
                                size="small"
                                checked={isOn}
                                loading={b.togglingKey === tpl.id}
                                onChange={(checked) => void b.handleToggleTemplate(tpl, checked)}
                              />
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  </div>

                  <div>
                    <div className={botPageStyles.sectionEyebrow}>
                      值守 Bot · 定时巡检（{b.activeRoomLabel}）
                    </div>
                    <div className={botPageStyles.iosGroup}>
                      {b.patrolTemplates.map((tpl) => {
                        const copy = SIMPLE_TEMPLATE_COPY[tpl.id] || {
                          title: tpl.name,
                          desc: tpl.summary,
                        };
                        const existing = b.primaryTemplateBots.get(tpl.id);
                        const isOn = existing?.status === 'active';
                        const isTripped = existing?.status === 'tripped';
                        const isCovered = existing
                          ? b.isBotCoveredBySchedules(existing.id, b.accountRemoteSchedules)
                          : false;
                        return (
                          <div key={tpl.id} className={botPageStyles.iosRow}>
                            <div className={botPageStyles.iosMain}>
                              <div className={botPageStyles.iosTitleLine}>
                                <span className={botPageStyles.iosTitle}>{copy.title}</span>
                                {existing && (
                                  <span className={botPageStyles.monoMuted}>{existing.id}</span>
                                )}
                                {existing?.workspace && (
                                  <span className={botPageStyles.monoMuted}>
                                    · {existing.workspace}
                                  </span>
                                )}
                                {isOn && isCovered && (
                                  <StatusChip tone="success" dot>
                                    已定时
                                  </StatusChip>
                                )}
                                {isTripped && <StatusChip tone="danger">已熔断</StatusChip>}
                              </div>
                              <div className={botPageStyles.iosDesc}>{copy.desc}</div>
                            </div>
                            <div className={botPageStyles.iosRight}>
                              {existing && (
                                <Button
                                  size="small"
                                  type="text"
                                  onClick={() => b.setEditingBot({ ...existing })}
                                >
                                  编辑
                                </Button>
                              )}
                              <Switch
                                size="small"
                                checked={isOn}
                                loading={b.togglingKey === tpl.id}
                                onChange={(checked) => void b.handleToggleTemplate(tpl, checked)}
                              />
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  </div>

                  {b.extraAccountBots.length > 0 && (
                    <div>
                      <div className={botPageStyles.sectionEyebrow}>自定义 Bot</div>
                      <div className={botPageStyles.iosGroup}>
                        {b.extraAccountBots.map((bot) => {
                          const isOn = bot.status === 'active';
                          const isWf = bot.bot_kind === 'workflow';
                          return (
                            <div key={bot.id} className={botPageStyles.iosRow}>
                              <div className={botPageStyles.iosMain}>
                                <div className={botPageStyles.iosTitleLine}>
                                  <span className={botPageStyles.iosTitle}>{bot.name}</span>
                                  <span className={botPageStyles.monoMuted}>
                                    {bot.id} · {isWf ? '流程' : '值守'}
                                    {bot.workspace ? ` · ${bot.workspace}` : ''}
                                  </span>
                                </div>
                                <div className={botPageStyles.iosDesc}>{bot.prompt}</div>
                              </div>
                              <div className={botPageStyles.iosRight}>
                                <Button
                                  size="small"
                                  type="text"
                                  onClick={() => b.setEditingBot({ ...bot })}
                                >
                                  编辑
                                </Button>
                                <Switch
                                  size="small"
                                  checked={isOn}
                                  loading={b.togglingKey === bot.id}
                                  onChange={(checked) =>
                                    void b.handleToggleExistingBot(bot, checked)
                                  }
                                />
                              </div>
                            </div>
                          );
                        })}
                      </div>
                    </div>
                  )}
                </div>
              ),
            },
            {
              key: 'schedule',
              label: `连接与定时 (${accountHealth?.activeRemoteCount ?? 0})`,
              children: (
                <div className="mb-stack-16">
                  <div>
                    <div className={botPageStyles.sectionEyebrow}>远端接单连接</div>
                    <div className={botPageStyles.iosGroup}>
                      <div className={botPageStyles.iosRow}>
                        <div className={botPageStyles.iosMain}>
                          <div className={botPageStyles.iosTitleLine}>
                            <span className={botPageStyles.iosTitle}>
                              {accountHealth?.label || '未绑定账号'}
                            </span>
                            <StatusChip tone={accountHealth?.tone || 'neutral'} dot>
                              {accountHealth?.activeRemoteCount ?? 0} 条自动规则
                            </StatusChip>
                          </div>
                          <div className={botPageStyles.iosDesc}>
                            {accountLastHeartbeat ? (
                              <>
                                最近心跳 <RelativeTime value={accountLastHeartbeat} />
                                {' · '}已启用 {b.activeAccountBots.length} 个 Bot
                              </>
                            ) : (
                              `已启用 ${b.activeAccountBots.length} 个 Bot · 复制口令粘贴到远端 AI 即可绑定`
                            )}
                          </div>
                        </div>
                        <Button
                          type="primary"
                          size="small"
                          icon={b.copiedPrompt ? <CheckOutlined /> : <CopyOutlined />}
                          disabled={b.activeAccountBots.length === 0}
                          onClick={() => void b.handleCopyStartPrompt()}
                        >
                          {b.copiedPrompt ? '已复制' : '复制激活口令'}
                        </Button>
                      </div>
                      <div className={botPageStyles.iosRow}>
                        <div className={botPageStyles.iosMain}>
                          <div className={botPageStyles.iosTitle}>兜底巡检频率</div>
                          <div className={botPageStyles.iosDesc}>
                            仅影响值守 Bot{b.isGeminiAccount ? '（Gemini 最低 1 小时）' : ''}
                          </div>
                        </div>
                        <Segmented
                          size="small"
                          value={b.cadenceKey}
                          onChange={(v) => void b.handleChangeCadence(v as CadenceKey)}
                          options={b.availableCadenceOptions.map((c) => ({
                            label: c.label,
                            value: c.value,
                          }))}
                        />
                      </div>
                    </div>
                  </div>

                  <div>
                    <div className={botPageStyles.sectionEyebrow}>快捷诊断与控制</div>
                    <div className={botPageStyles.iosGroup}>
                      <div className={botPageStyles.iosRow}>
                        <div className={botPageStyles.diagToolbar}>
                          <Button
                            size="small"
                            icon={<ReloadOutlined />}
                            loading={b.verifying}
                            onClick={() => void b.handleVerifyNow()}
                          >
                            归属检测
                          </Button>
                          <Button
                            size="small"
                            loading={b.dryRunLoading}
                            onClick={() => void b.handleDryRunHeartbeat()}
                          >
                            模拟心跳
                          </Button>
                          <Button
                            size="small"
                            loading={b.testingWakeEmail}
                            onClick={() => void b.handleTestWakeEmail()}
                          >
                            测试唤醒邮件
                          </Button>
                          <Button
                            size="small"
                            icon={<SyncOutlined />}
                            loading={b.syncingAction === 'update_schedule'}
                            onClick={() =>
                              void b.handleQuickDirective(
                                'update_schedule',
                                `同步巡检频率为 ${b.cadenceInfo.label}`
                              )
                            }
                          >
                            同步频率
                          </Button>
                          <Button
                            size="small"
                            icon={<PauseCircleOutlined />}
                            loading={b.syncingAction === 'pause_schedule'}
                            onClick={() =>
                              void b.handleQuickDirective(
                                'pause_schedule',
                                '用户主动暂停远端定时巡检'
                              )
                            }
                          >
                            暂停定时
                          </Button>
                        </div>
                      </div>

                      {b.dryRunResult && (
                        <div className={botPageStyles.iosRow}>
                          <div className={botPageStyles.iosMain}>
                            <div className={botPageStyles.iosTitleLine}>
                              <StatusChip
                                tone={b.dryRunResult.payload?.needs_attention ? 'warning' : 'success'}
                                dot
                              >
                                {b.dryRunResult.payload?.needs_attention ? '需唤醒' : '静默健康'}
                              </StatusChip>
                              <span className={botPageStyles.monoMuted}>
                                {b.dryRunResult.bytes} B · ~{b.dryRunResult.est_tokens} tokens
                              </span>
                            </div>
                            <div className={botPageStyles.iosDesc}>
                              {b.dryRunResult.payload?.attention_reasons?.length
                                ? b.dryRunResult.payload.attention_reasons.join('、')
                                : '无待办异常，条件定时保持静默'}
                            </div>
                          </div>
                          <Button size="small" type="text" onClick={() => b.setDryRunResult(null)}>
                            收起
                          </Button>
                        </div>
                      )}
                    </div>
                  </div>

                  <Collapse
                    size="small"
                    ghost
                    items={[
                      {
                        key: 'advanced',
                        label: `高级配置与已登记规则 (${b.accountRemoteSchedules.length})`,
                        children: (
                          <div className="mb-stack-12">
                            <div className={botPageStyles.actionRow}>
                              <Button
                                size="small"
                                icon={<CopyOutlined />}
                                onClick={() => void b.handleCopyVerifyProbe()}
                              >
                                复制自检探针
                              </Button>
                              <Button
                                size="small"
                                icon={<CopyOutlined />}
                                onClick={() => void b.handleCopyPullPrompt()}
                              >
                                核对远端定时
                              </Button>
                              <Button
                                size="small"
                                onClick={() => b.setShowPromptPreview(!b.showPromptPreview)}
                              >
                                {b.showPromptPreview ? '收起提示词' : '查看提示词'}
                              </Button>
                            </div>

                            {b.showPromptPreview && (
                              <div className="mb-stack-8">
                                <Input
                                  size="small"
                                  addonBefore="MCP 呼出名"
                                  value={b.mcpMention}
                                  onChange={(e) => b.setMcpMention(e.target.value)}
                                  placeholder="@McpHome"
                                />
                                <CodeBlock code={b.buildStartPrompt()} language="text" />
                              </div>
                            )}

                            {b.accountRemoteSchedules.length > 0 && (
                              <div className={botPageStyles.iosGroup}>
                                {b.accountRemoteSchedules.map((rs) => (
                                  <div key={rs.id} className={botPageStyles.iosRow}>
                                    <div className={botPageStyles.iosMain}>
                                      <div className={botPageStyles.iosTitleLine}>
                                        <span className={botPageStyles.iosTitle}>{rs.name}</span>
                                        <span className={botPageStyles.monoMuted}>
                                          {rs.peer_client}
                                          {rs.cadence ? ` · ${rs.cadence}` : ''}
                                        </span>
                                      </div>
                                    </div>
                                    <Popconfirm
                                      title="移除这条本地记录？（不会直接删除远端定时）"
                                      onConfirm={() => void b.handleDeleteRemoteSchedule(rs.id)}
                                    >
                                      <Button
                                        size="small"
                                        type="text"
                                        danger
                                        icon={<DeleteOutlined />}
                                      />
                                    </Popconfirm>
                                  </div>
                                ))}
                              </div>
                            )}
                          </div>
                        ),
                      },
                    ]}
                  />
                </div>
              ),
            },
            {
              key: 'cards',
              label: `巡检卡 (${b.cards.length})`,
              children: (
                <BotPatrolAndWorkersSection
                  quickCardTitle={b.quickCardTitle}
                  onChangeQuickCardTitle={b.setQuickCardTitle}
                  quickCardWorkspace={b.quickCardWorkspace}
                  onChangeQuickCardWorkspace={b.setQuickCardWorkspace}
                  workspaces={b.workspaces}
                  addingCard={b.addingCard}
                  onAddQuickCard={() => void b.handleAddQuickCard()}
                  cards={b.cards}
                  onToggleCard={(c, checked) => void b.handleToggleCard(c, checked)}
                  onDeleteCard={(id) => void b.handleDeleteCard(id)}
                  workers={b.workers}
                  showWorkers={false}
                />
              ),
            },
          ]}
        />
      </Drawer>

      <BotEditorDrawerAndModal
        editingBot={b.editingBot}
        savingEdit={b.savingEdit}
        accounts={b.accounts}
        workspaces={b.workspaces}
        cadenceOptions={CADENCE_OPTIONS}
        onCloseEdit={() => b.setEditingBot(null)}
        onChangeEditingBot={b.setEditingBot}
        onSaveEdit={() => void b.handleSaveEdit()}
        onDeleteBot={(bot) => void b.handleDeleteBot(bot)}
        customOpen={b.customOpen}
        selectedAccountName={selectedAccount?.name || 'AI 助手'}
        customKind={b.customKind}
        customName={b.customName}
        customWorkspace={b.customWorkspace}
        customPrompt={b.customPrompt}
        savingCustom={b.savingCustom}
        onCloseCustom={() => b.setCustomOpen(false)}
        onChangeCustomKind={b.setCustomKind}
        onChangeCustomName={b.setCustomName}
        onChangeCustomWorkspace={b.setCustomWorkspace}
        onChangeCustomPrompt={b.setCustomPrompt}
        onCreateCustomBot={() => void b.handleCreateCustomBot()}
      />
    </>
  );
}
