import React, { useState } from 'react';
import { Button, Popover, Space, message } from 'antd';
import {
  CheckCircleOutlined,
  EditOutlined,
  EyeOutlined,
  PlayCircleOutlined,
  StopOutlined,
} from '@ant-design/icons';
import { PolicyProfile, TokenItem, WorkspaceItem, apiFetch } from '../../api';
import { useNavigation } from '../../utils/navigation';
import { AccessDecision, computeFolderAccess } from '../../utils/terminology';

export interface EffectiveAccessProps {
  mode: 'by-folder' | 'by-connection';
  folders: WorkspaceItem[];
  policy?: PolicyProfile;
  policies?: PolicyProfile[];
  connections?: TokenItem[];
  onUpdated?: () => void;
}

export const EffectiveAccess: React.FC<EffectiveAccessProps> = ({
  mode,
  folders,
  policy,
  policies = [],
  connections = [],
  onUpdated,
}) => {
  const { status, navigate, setGlobalWriteMode } = useNavigation();
  const [fixingKey, setFixingKey] = useState<string | null>(null);
  const globalMode = status?.mode || 'readonly';

  const handleFix = async (
    decision: AccessDecision,
    folder: WorkspaceItem,
    rowPolicy?: PolicyProfile,
    key?: string
  ) => {
    if (!decision.fixType) return;
    setFixingKey(key || null);
    try {
      if (decision.fixType === 'enable_global') {
        await setGlobalWriteMode('readwrite');
        onUpdated?.();
      } else if (decision.fixType === 'enable_folder_rw') {
        await apiFetch(`/api/admin/workspaces/${encodeURIComponent(folder.name)}`, {
          method: 'PUT',
          body: JSON.stringify({ permission: 'RW' }),
        });
        message.success(`已将文件夹 ${folder.name} 改为可修改`);
        onUpdated?.();
      } else if (decision.fixType === 'open_policy_write') {
        navigate('policies', {
          policy: rowPolicy?.id || policy?.id,
          focus: 'policy-group-write',
        });
      } else if (decision.fixType === 'open_policy_exec' || decision.fixType === 'add_cmd') {
        navigate('policies', {
          policy: rowPolicy?.id || policy?.id,
          focus: 'policy-group-exec',
        });
      }
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setFixingKey(null);
    }
  };

  const renderCell = (
    decision: AccessDecision,
    actionName: string,
    folder: WorkspaceItem,
    rowPolicy: PolicyProfile | undefined,
    cellKey: string
  ) => {
    if (decision.allowed) {
      return (
        <span className="text-success" title={`允许${actionName}`}>
          <CheckCircleOutlined />
        </span>
      );
    }
    return (
      <Popover
        trigger="hover"
        content={
          <div style={{ maxWidth: 260 }}>
            <div className="text-12 fw-600 text-primary" style={{ marginBottom: 4 }}>
              无法{actionName}
            </div>
            <div className="text-12 text-secondary" style={{ marginBottom: 8 }}>
              {decision.reason}
            </div>
            {decision.fixLabel && (
              <Button
                size="small"
                type="primary"
                loading={fixingKey === cellKey}
                onClick={() => handleFix(decision, folder, rowPolicy, cellKey)}
              >
                {decision.fixLabel}
              </Button>
            )}
          </div>
        }
      >
        <span className="text-tertiary" style={{ cursor: 'pointer' }}>
          <StopOutlined />
        </span>
      </Popover>
    );
  };

  if (mode === 'by-folder') {
    if (folders.length === 0) {
      return <div className="text-12 text-secondary">暂未关联任何项目文件夹</div>;
    }
    return (
      <table className="effective-access-table">
        <thead>
          <tr>
            <th>项目文件夹</th>
            <th>
              <Space size={4}>
                <EyeOutlined />
                <span>查看</span>
              </Space>
            </th>
            <th>
              <Space size={4}>
                <EditOutlined />
                <span>修改</span>
              </Space>
            </th>
            <th>
              <Space size={4}>
                <PlayCircleOutlined />
                <span>运行命令</span>
              </Space>
            </th>
          </tr>
        </thead>
        <tbody>
          {folders.map((folder) => {
            const access = computeFolderAccess(globalMode, folder, policy);
            return (
              <tr key={folder.name}>
                <td>
                  <Button
                    type="link"
                    size="small"
                    style={{ padding: 0 }}
                    onClick={() => navigate('folders', { folder: folder.name })}
                  >
                    {folder.name}
                  </Button>
                </td>
                <td>{renderCell(access.view, '查看', folder, policy, `${folder.name}:v`)}</td>
                <td>{renderCell(access.edit, '修改', folder, policy, `${folder.name}:e`)}</td>
                <td>{renderCell(access.exec, '运行命令', folder, policy, `${folder.name}:x`)}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
    );
  }

  const targetFolder = folders[0];
  if (!targetFolder || connections.length === 0) {
    return <div className="text-12 text-secondary">暂无可访问此文件夹的 AI 连接</div>;
  }

  return (
    <table className="effective-access-table">
      <thead>
        <tr>
          <th>AI 连接</th>
          <th>
            <Space size={4}>
              <EyeOutlined />
              <span>查看</span>
            </Space>
          </th>
          <th>
            <Space size={4}>
              <EditOutlined />
              <span>修改</span>
            </Space>
          </th>
          <th>
            <Space size={4}>
              <PlayCircleOutlined />
              <span>运行命令</span>
            </Space>
          </th>
        </tr>
      </thead>
      <tbody>
        {connections.map((conn) => {
          const connPolicy = policies.find((p) => p.id === conn.policy_id);
          const access = computeFolderAccess(globalMode, targetFolder, connPolicy);
          return (
            <tr key={conn.id}>
              <td>
                <Button
                  type="link"
                  size="small"
                  style={{ padding: 0 }}
                  onClick={() => navigate('connections', { conn: conn.name })}
                >
                  {conn.name}
                </Button>
              </td>
              <td>{renderCell(access.view, '查看', targetFolder, connPolicy, `${conn.id}:v`)}</td>
              <td>{renderCell(access.edit, '修改', targetFolder, connPolicy, `${conn.id}:e`)}</td>
              <td>{renderCell(access.exec, '运行命令', targetFolder, connPolicy, `${conn.id}:x`)}</td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
};
