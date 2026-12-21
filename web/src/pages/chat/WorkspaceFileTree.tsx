import React, { useEffect, useMemo, useState } from 'react';
import { Button, Input, Spin, Tag, Tooltip, Tree } from 'antd';
import type { DataNode } from 'antd/es/tree';
import {
  CheckCircleFilled,
  FileTextOutlined,
  FolderOutlined,
  ReloadOutlined,
  SearchOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../../api';
import styles from '../devPages.module.css';

export interface WorkspaceFileEntry {
  path: string;
  size: number;
}

interface WorkspaceFileTreeProps {
  workspace: string;
  selectedFiles: string[];
  onToggleFile: (relPath: string) => void;
}

interface InternalNode {
  name: string;
  path: string;
  isFile: boolean;
  size?: number;
  children: Map<string, InternalNode>;
}

function buildTreeNodes(
  files: WorkspaceFileEntry[],
  selectedSet: Set<string>
): { nodes: DataNode[]; allFolderKeys: string[] } {
  const root: InternalNode = {
    name: '',
    path: '',
    isFile: false,
    children: new Map(),
  };
  const folderKeys: string[] = [];

  for (const f of files) {
    const parts = f.path.split('/').filter(Boolean);
    let cur = root;
    let acc = '';
    for (let i = 0; i < parts.length; i++) {
      const part = parts[i];
      acc = acc ? `${acc}/${part}` : part;
      const isLast = i === parts.length - 1;
      let child = cur.children.get(part);
      if (!child) {
        child = {
          name: part,
          path: acc,
          isFile: isLast,
          size: isLast ? f.size : undefined,
          children: new Map(),
        };
        cur.children.set(part, child);
        if (!isLast) {
          folderKeys.push(`dir:${acc}`);
        }
      }
      cur = child;
    }
  }

  const toDataNodes = (node: InternalNode): DataNode[] => {
    const entries = Array.from(node.children.values()).sort((a, b) => {
      if (a.isFile !== b.isFile) return a.isFile ? 1 : -1;
      return a.name.localeCompare(b.name);
    });
    return entries.map((item) => {
      if (item.isFile) {
        const selected = selectedSet.has(item.path);
        return {
          key: `file:${item.path}`,
          isLeaf: true,
          icon: selected ? (
            <CheckCircleFilled className="mb-accent" />
          ) : (
            <FileTextOutlined className="mb-muted" />
          ),
          title: (
            <span
              className={
                selected
                  ? 'mb-mono mb-text-xs mb-accent mb-fw-600'
                  : 'mb-mono mb-text-xs mb-text'
              }
              title={item.path}
            >
              {item.name}
            </span>
          ),
        };
      }
      return {
        key: `dir:${item.path}`,
        isLeaf: false,
        icon: <FolderOutlined className="mb-muted" />,
        title: <span className="mb-text-xs mb-text mb-fw-500">{item.name}</span>,
        children: toDataNodes(item),
      };
    });
  };

  return { nodes: toDataNodes(root), allFolderKeys: folderKeys };
}

export function WorkspaceFileTree({
  workspace,
  selectedFiles,
  onToggleFile,
}: WorkspaceFileTreeProps) {
  const [query, setQuery] = useState('');
  const [files, setFiles] = useState<WorkspaceFileEntry[]>([]);
  const [loading, setLoading] = useState(false);
  const [expandedKeys, setExpandedKeys] = useState<React.Key[]>([]);

  const loadFiles = async (q: string) => {
    if (!workspace) {
      setFiles([]);
      return;
    }
    setLoading(true);
    try {
      const res = await apiFetch<{ files: WorkspaceFileEntry[] }>(
        `/api/admin/workspaces/${encodeURIComponent(workspace)}/files?q=${encodeURIComponent(q.trim())}&limit=100`
      );
      setFiles(res.files || []);
    } catch {
      setFiles([]);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    const timer = window.setTimeout(() => {
      void loadFiles(query);
    }, 180);
    return () => window.clearTimeout(timer);
  }, [workspace, query]);

  const selectedSet = useMemo(() => new Set(selectedFiles), [selectedFiles]);

  const { nodes, allFolderKeys } = useMemo(
    () => buildTreeNodes(files, selectedSet),
    [files, selectedSet]
  );

  useEffect(() => {
    if (query.trim()) {
      setExpandedKeys(allFolderKeys);
    } else {
      const topLevel = allFolderKeys.filter((k) => !k.slice(4).includes('/'));
      setExpandedKeys(topLevel.slice(0, 6));
    }
  }, [query, workspace, allFolderKeys]);

  return (
    <div className="mb-stack-8">
      <div className="mb-row">
        <Input
          size="small"
          allowClear
          prefix={<SearchOutlined className="mb-tertiary" />}
          placeholder="搜索文件树..."
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          className={styles.flex1}
        />
        <Tooltip title="刷新文件树">
          <Button
            size="small"
            icon={<ReloadOutlined />}
            loading={loading}
            onClick={() => void loadFiles(query)}
          />
        </Tooltip>
      </div>

      <div className="mb-row-between">
        <span className="mb-text-xs mb-muted">点击文件加入 @上下文</span>
        {selectedFiles.length > 0 && (
          <Tag color="geekblue" className={styles.m0}>
            已选 {selectedFiles.length}
          </Tag>
        )}
      </div>

      <div className={styles.treeScroll}>
        {loading && files.length === 0 ? (
          <div className={styles.centerPad}>
            <Spin size="small" />
          </div>
        ) : !workspace ? (
          <div className={`mb-text-xs mb-muted ${styles.centerPad}`}>请先选择一个项目空间</div>
        ) : nodes.length === 0 ? (
          <div className={`mb-text-xs mb-muted ${styles.centerPad}`}>未找到匹配文件</div>
        ) : (
          <Tree
            showIcon
            blockNode
            selectable={false}
            treeData={nodes}
            expandedKeys={expandedKeys}
            onExpand={(keys) => setExpandedKeys(keys)}
            onClick={(_e, node) => {
              const key = String(node.key || '');
              if (key.startsWith('file:')) {
                onToggleFile(key.slice(5));
              } else if (key.startsWith('dir:')) {
                setExpandedKeys((prev) =>
                  prev.includes(key) ? prev.filter((k) => k !== key) : [...prev, key]
                );
              }
            }}
          />
        )}
      </div>
    </div>
  );
}
