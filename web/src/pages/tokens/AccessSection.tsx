import { Collapse, Select } from 'antd';
import { PolicyProfile, WorkspaceItem } from '../../api';
import { EffectiveAccess, Section } from '../../components/ui';
import { getPolicyDisplayName } from '../../utils/terminology';
import type { UnifiedConnection } from './ConnectionDetailDrawer';
import styles from './tokens.module.css';

export interface AccessSectionProps {
  connection: UnifiedConnection;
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
}

export function AccessSection({
  connection,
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
}: AccessSectionProps) {
  return (
    <Section
      title="2. 它能操作本机的哪些资源"
      description="选择权限方案与可访问文件夹，实际生效权限会综合全局读写总开关与文件夹开关。"
    >
      <div className="mb-stack-12">
        <div className={styles.accessGrid}>
          <div>
            <div className={styles.fieldLabel}>权限方案</div>
            <Select
              className="mb-w-full"
              popupMatchSelectWidth={false}
              optionFilterProp="label"
              value={policyId}
              disabled={isDisabled}
              onChange={(v) => {
                if (connection.kind === 'token') {
                  void onChangePolicy(connection.item.id, v);
                } else if (onChangeOAuthConfig) {
                  void onChangeOAuthConfig(connection.item.client_id, { default_policy_id: v });
                }
              }}
              options={policies.map((p) => ({
                value: p.id,
                label: getPolicyDisplayName(p.id, p.name),
              }))}
            />
          </div>

          <div>
            <div className={styles.fieldLabel}>可访问的本机文件夹（留空表示全部）</div>
            <Select
              mode="multiple"
              showSearch
              optionFilterProp="label"
              popupMatchSelectWidth={false}
              className="mb-w-full"
              placeholder="全部本机项目文件夹"
              value={allowedWs}
              disabled={isDisabled}
              onChange={(vals) => {
                if (connection.kind === 'token') {
                  void onChangeWorkspaces(connection.item.id, vals);
                } else if (onChangeOAuthConfig) {
                  void onChangeOAuthConfig(connection.item.client_id, {
                    allowed_workspaces: vals,
                  });
                }
              }}
              options={workspaces.map((w) => ({
                value: w.name,
                label: `${w.name}（${w.permission === 'RW' ? '可修改' : '只读'}）`,
              }))}
            />
          </div>
        </div>

        <Collapse
          size="small"
          items={[
            {
              key: 'effective',
              label: `实际生效权限（${accessibleFolders.length} 个文件夹，点击展开查看原因并一键修复）`,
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
    </Section>
  );
}
