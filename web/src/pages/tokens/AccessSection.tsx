import { useEffect, useMemo, useState } from 'react';
import { Button, Collapse, Input, Segmented, Switch, message } from 'antd';
import {
  CheckOutlined,
  FolderOutlined,
  RightOutlined,
  SearchOutlined,
} from '@ant-design/icons';
import { PolicyProfile, TokenItem, WorkspaceItem, apiFetch } from '../../api';
import { EffectiveAccess, StatusChip } from '../../components/ui';
import { useNavigation } from '../../utils/navigation';
import { POLICY_FRIENDLY_DESC, getPolicyDisplayName } from '../../utils/terminology';
import type { ToolGroupItem } from '../../components/ToolGroupsAndPinsSection';
import type { UnifiedConnection } from './ConnectionDetailDrawer';
import styles from './tokens.module.css';

const BUILTIN_TOOL_SCENES: { id: string; title: string; badge?: string; desc: string }[] = [
  {
    id: '',
    title: '全量工具（默认）',
    desc: '按上方权限方案开放全部可用工具，适合全能型 AI 助手',
  },
  {
    id: 'daily-office',
    title: '日常办公（安全精简）',
    badge: '大众推荐',
    desc: '只保留文件读写、一键撤销、图片传图、临时分享与截屏，隐藏命令行与高危操作，上手最安心',
  },
  {
    id: 'coding-core',
    title: '纯代码开发',
    badge: '省 Token 推荐',
    desc: '只保留读/改代码、搜索、跑命令、任务与 Git 分支，隐藏桌面控制与系统运维',
  },
  {
    id: 'ops-readonly',
    title: '只读巡检排查',
    desc: '只保留看代码、查系统负载、进程、端口与日志，零修改风险',
  },
  {
    id: 'patrol-only',
    title: '轻量巡检通知',
    desc: '只保留任务管理、巡检与消息询问，上下文占用最低',
  },
  {
    id: 'desktop-rpa',
    title: '桌面自动化',
    desc: '只保留屏幕截图、界面元素识别与窗口控制工具',
  },
];

export interface AccessSectionProps {
  connection: UnifiedConnection;
  activeRuntimeToken?: TokenItem | null;
  policies: PolicyProfile[];
  workspaces: WorkspaceItem[];
  accessibleFolders: WorkspaceItem[];
  currentPolicy?: PolicyProfile;
  policyId: string;
  allowedWs: string[];
  isDisabled: boolean;
  onChangePolicy: (tokenId: string, policyId: string) => Promise<void>;
  onChangeWorkspaces: (tokenId: string, allowedWorkspaces: string[]) => Promise<void>;
  onChangeOAuthConfig?: (
    clientId: string,
    patch: { default_policy_id?: string; allowed_workspaces?: string[] }
  ) => Promise<void>;
  onReload: () => void;
  onCloseDrawer?: () => void;
}

export function AccessSection({
  connection,
  activeRuntimeToken,
  policies,
  workspaces,
  accessibleFolders,
  currentPolicy,
  policyId,
  allowedWs,
  isDisabled,
  onChangePolicy,
  onChangeWorkspaces,
  onChangeOAuthConfig,
  onReload,
  onCloseDrawer,
}: AccessSectionProps) {
  const { navigate } = useNavigation();
  const [folderKw, setFolderKw] = useState('');
  const [updatingKey, setUpdatingKey] = useState<string | null>(null);
  const [customGroups, setCustomGroups] = useState<ToolGroupItem[]>([]);

  useEffect(() => {
    void apiFetch<ToolGroupItem[]>('/api/admin/tool-groups')
      .then((list) => setCustomGroups((list || []).filter((g) => g.enabled)))
      .catch(() => setCustomGroups([]));
  }, []);

  const currentToolProfile = activeRuntimeToken?.tool_profile || '';

  const applyToolScene = async (nextProfile: string) => {
    if (isDisabled || !activeRuntimeToken || nextProfile === currentToolProfile) return;
    setUpdatingKey(`scene:${nextProfile}`);
    try {
      await apiFetch(`/api/admin/tokens/${encodeURIComponent(activeRuntimeToken.id)}/profile`, {
        method: 'PUT',
        body: JSON.stringify({ tool_profile: nextProfile }),
      });
      message.success('已切换工具场景包（无需修改客户端地址，立即生效）');
      onReload();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '切换工具场景包失败');
    } finally {
      setUpdatingKey(null);
    }
  };

  const scopeMode: 'all' | 'selected' = allowedWs.length === 0 ? 'all' : 'selected';

  const filteredWorkspaces = useMemo(() => {
    const q = folderKw.trim().toLowerCase();
    if (!q) return workspaces;
    return workspaces.filter(
      (w) =>
        w.name.toLowerCase().includes(q) ||
        (w.description || '').toLowerCase().includes(q) ||
        w.path.toLowerCase().includes(q)
    );
  }, [workspaces, folderKw]);

  const applyPolicy = async (nextPolicyId: string) => {
    if (isDisabled || nextPolicyId === policyId) return;
    setUpdatingKey(`policy:${nextPolicyId}`);
    try {
      if (connection.kind === 'token') {
        await onChangePolicy(connection.item.id, nextPolicyId);
      } else if (onChangeOAuthConfig) {
        await onChangeOAuthConfig(connection.item.client_id, { default_policy_id: nextPolicyId });
      }
    } finally {
      setUpdatingKey(null);
    }
  };

  const applyWorkspaces = async (nextList: string[], key: string) => {
    if (isDisabled) return;
    setUpdatingKey(key);
    try {
      if (connection.kind === 'token') {
        await onChangeWorkspaces(connection.item.id, nextList);
      } else if (onChangeOAuthConfig) {
        await onChangeOAuthConfig(connection.item.client_id, { allowed_workspaces: nextList });
      }
    } finally {
      setUpdatingKey(null);
    }
  };

  const handleScopeChange = (mode: 'all' | 'selected') => {
    if (mode === scopeMode) return;
    if (mode === 'all') {
      void applyWorkspaces([], 'scope');
    } else {
      // Transition from "All Projects" -> "Selected Projects": pre-select first project (or all if <=3)
      // so the user immediately sees switches without accidentally locking out everything.
      const initial =
        workspaces.length > 0
          ? workspaces.slice(0, Math.min(workspaces.length, 3)).map((w) => w.name)
          : [];
      if (initial.length > 0) {
        void applyWorkspaces(initial, 'scope');
      }
    }
  };

  const handleToggleFolder = (wsName: string, checked: boolean) => {
    const currentSet = new Set(allowedWs);
    if (checked) {
      currentSet.add(wsName);
    } else {
      currentSet.delete(wsName);
    }
    const next = Array.from(currentSet);
    // In MCP Box, empty allowed_workspaces means "All Projects".
    // If user explicitly unchecks the last selected project, keep scope intentional by staying on 'all' only via segmented control;
    // here if next is empty we pass [] which resets to all, OR keep at least 1 unless user switches scope.
    void applyWorkspaces(next, `ws:${wsName}`);
  };

  return (
    <div className="mb-stack-20">
      {/* Group 1: iOS-style Permission Level (Checkmark List) */}
      <div className={styles.iosSection}>
        <div className={styles.iosSectionHeader}>
          <span>允许「{connection.item.name}」执行的操作</span>
          <Button
            type="link"
            size="small"
            className={styles.iosLinkBtn}
            onClick={() => {
              onCloseDrawer?.();
              navigate('policies', { policy: policyId });
            }}
          >
            自定义权限细则 <RightOutlined className={styles.iosChevronSm} />
          </Button>
        </div>

        <div className={styles.iosGroup}>
          {policies.map((p) => {
            const selected = p.id === policyId;
            const desc = POLICY_FRIENDLY_DESC[p.id] || p.description || '自定义工具与命令白名单方案';
            return (
              <div
                key={p.id}
                className={`${styles.iosRow} ${styles.iosRowPlain} ${
                  isDisabled ? styles.iosRowInactive : styles.iosRowClickable
                }`}
                onClick={() => void applyPolicy(p.id)}
              >
                <div className={styles.iosRowMain}>
                  <div className={styles.iosRowTitleLine}>
                    <span className={styles.iosRowTitle}>{getPolicyDisplayName(p.id, p.name)}</span>
                    {p.level === 'full' && <StatusChip tone="warning">高权限</StatusChip>}
                  </div>
                  <div className={styles.iosRowSub}>{desc}</div>
                </div>
                <div className={styles.iosRowRight}>
                  {updatingKey === `policy:${p.id}` ? (
                    <span className="mb-text-xs mb-muted">保存中…</span>
                  ) : selected ? (
                    <CheckOutlined className={styles.iosCheck} />
                  ) : null}
                </div>
              </div>
            );
          })}
        </div>
        <div className={styles.iosSectionFooter}>
          类似 iOS 权限分级：实际写入能力同时受顶部「允许 AI 修改」总开关和单个项目的只读/可修改开关约束。
        </div>
      </div>

      {/* Group 2: iOS Photos-style Project Access Scope */}
      <div className={styles.iosSection}>
        <div className={styles.iosSectionHeader}>
          <span>允许访问的项目文件夹</span>
          <span className="mb-tabular">
            {scopeMode === 'all'
              ? `全部 ${workspaces.length} 个`
              : `已选 ${allowedWs.length} / ${workspaces.length} 个`}
          </span>
        </div>

        <div className={styles.iosGroup}>
          <div className={`${styles.iosRow} ${styles.iosRowPlain}`}>
            <div className={styles.iosRowMain}>
              <span className={styles.iosRowTitle}>项目范围</span>
              <span className={styles.iosRowSub}>
                {scopeMode === 'all'
                  ? '新添加的项目也会自动对此 AI 可见'
                  : '仅下方打开开关的项目对此 AI 可见'}
              </span>
            </div>
            <Segmented
              size="small"
              disabled={isDisabled || workspaces.length === 0}
              value={scopeMode}
              onChange={(v) => handleScopeChange(v as 'all' | 'selected')}
              options={[
                { value: 'all', label: '全部项目' },
                { value: 'selected', label: '仅选定项目' },
              ]}
            />
          </div>

          {scopeMode === 'selected' && (
            <>
              {workspaces.length > 6 && (
                <div className={styles.iosSearchWrap}>
                  <Input
                    size="small"
                    allowClear
                    prefix={<SearchOutlined className="mb-muted" />}
                    placeholder="快速筛选项目名称或路径…"
                    value={folderKw}
                    onChange={(e) => setFolderKw(e.target.value)}
                  />
                </div>
              )}
              <div className={styles.iosFolderScroll}>
                {filteredWorkspaces.map((w) => {
                  const checked = allowedWs.includes(w.name);
                  const isRw = w.permission === 'RW';
                  return (
                    <div key={w.name} className={styles.iosRow}>
                      <span
                        className={`${styles.iosAppIcon} ${
                          checked ? styles.iosAppIconFolder : styles.iosAppIconMuted
                        }`}
                      >
                        <FolderOutlined />
                      </span>
                      <div className={styles.iosRowMain}>
                        <div className={styles.iosRowTitleLine}>
                          <span className={styles.iosRowTitle}>{w.name}</span>
                          <StatusChip tone={isRw ? 'success' : 'neutral'}>
                            {isRw ? '可修改' : '只读'}
                          </StatusChip>
                        </div>
                        <div className={styles.iosRowSub}>{w.description || w.path}</div>
                      </div>
                      <div className={styles.iosRowRight}>
                        <Switch
                          size="small"
                          checked={checked}
                          loading={updatingKey === `ws:${w.name}`}
                          disabled={isDisabled}
                          onChange={(v) => handleToggleFolder(w.name, v)}
                        />
                      </div>
                    </div>
                  );
                })}
              </div>
            </>
          )}
        </div>
        <div className={styles.iosSectionFooter}>
          提示：取消最后一个选定项目会自动恢复为「全部项目」；如需完全暂停此 AI，请停用连接。
        </div>
      </div>

      {/* Group 3: Pre-designed Tool Scene Packages (+ Custom Tool Groups) */}
      {activeRuntimeToken && (
        <div className={styles.iosSection}>
          <div className={styles.iosSectionHeader}>
            <span>工具场景包（精简暴露给此 AI 的工具、省 Token）</span>
            <Button
              type="link"
              size="small"
              className={styles.iosLinkBtn}
              onClick={() => {
                onCloseDrawer?.();
                navigate('policies');
              }}
            >
              自定义场景包 <RightOutlined className={styles.iosChevronSm} />
            </Button>
          </div>
          <div className={styles.iosGroup}>
            {BUILTIN_TOOL_SCENES.map((scene) => {
              const selected = currentToolProfile === scene.id;
              return (
                <div
                  key={scene.id || 'full'}
                  className={`${styles.iosRow} ${styles.iosRowPlain} ${
                    isDisabled ? styles.iosRowInactive : styles.iosRowClickable
                  }`}
                  onClick={() => void applyToolScene(scene.id)}
                >
                  <div className={styles.iosRowMain}>
                    <div className={styles.iosRowTitleLine}>
                      <span className={styles.iosRowTitle}>{scene.title}</span>
                      {scene.badge && <StatusChip tone="accent">{scene.badge}</StatusChip>}
                    </div>
                    <div className={styles.iosRowSub}>{scene.desc}</div>
                  </div>
                  <div className={styles.iosRowRight}>
                    {updatingKey === `scene:${scene.id}` ? (
                      <span className="mb-text-xs mb-muted">保存中…</span>
                    ) : selected ? (
                      <CheckOutlined className={styles.iosCheck} />
                    ) : null}
                  </div>
                </div>
              );
            })}
            {customGroups.map((g) => {
              const profileKey = `group:${g.id}`;
              const selected = currentToolProfile === profileKey;
              return (
                <div
                  key={profileKey}
                  className={`${styles.iosRow} ${styles.iosRowPlain} ${
                    isDisabled ? styles.iosRowInactive : styles.iosRowClickable
                  }`}
                  onClick={() => void applyToolScene(profileKey)}
                >
                  <div className={styles.iosRowMain}>
                    <div className={styles.iosRowTitleLine}>
                      <span className={styles.iosRowTitle}>{g.name}</span>
                      <StatusChip tone="neutral">自定义</StatusChip>
                    </div>
                    <div className={styles.iosRowSub}>
                      {g.description || `自定义工具分组（${g.included_tools.join(', ') || '全部'}）`}
                    </div>
                  </div>
                  <div className={styles.iosRowRight}>
                    {updatingKey === `scene:${profileKey}` ? (
                      <span className="mb-text-xs mb-muted">保存中…</span>
                    ) : selected ? (
                      <CheckOutlined className={styles.iosCheck} />
                    ) : null}
                  </div>
                </div>
              );
            })}
          </div>
          <div className={styles.iosSectionFooter}>
            直接在此切换即可生效，无需重新在 AI 客户端里配置地址；也可以前往「权限方案」新建自定义场景包。
          </div>
        </div>
      )}

      {/* Group 4: Effective Access Audit (Collapsed by default) */}
      <Collapse
        size="small"
        items={[
          {
            key: 'effective',
            label: `实际生效权限检查（${accessibleFolders.length} 个可见项目，展开可一键修复冲突）`,
            children: (
              <EffectiveAccess
                mode="by-folder"
                folders={accessibleFolders}
                policy={currentPolicy}
                onUpdated={onReload}
              />
            ),
          },
        ]}
      />
    </div>
  );
}
