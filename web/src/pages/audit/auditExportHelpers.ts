import { createElement } from 'react';
import { Input, Modal, Radio, Select, message } from 'antd';
import { AuditRecord, apiFetch, getAdminToken } from '../../api';

export function exportAuditsJson(audits: AuditRecord[]) {
  const blob = new Blob([JSON.stringify(audits, null, 2)], { type: 'application/json' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = `mcp-activity-${new Date().toISOString().slice(0, 10)}.json`;
  a.click();
  URL.revokeObjectURL(url);
}

export async function downloadServerAuditExport(
  format: 'csv' | 'jsonl',
  opts: { folderFilter: string; statusFilter: string; keyword: string }
) {
  try {
    const token = getAdminToken();
    const qs = new URLSearchParams({ format, limit: '5000' });
    if (opts.folderFilter) qs.set('workspace', opts.folderFilter);
    if (opts.statusFilter) qs.set('status', opts.statusFilter);
    if (opts.keyword) qs.set('keyword', opts.keyword);
    const res = await fetch(`/api/admin/audits/export?${qs.toString()}`, {
      headers: token ? { Authorization: `Bearer ${token}`, 'x-admin-token': token } : {},
    });
    if (!res.ok) throw new Error(`导出失败 (${res.status})`);
    const blob = await res.blob();
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `mcp-audits.${format}`;
    a.click();
    URL.revokeObjectURL(url);
    message.success(`已导出 ${format.toUpperCase()} 审计日志`);
  } catch (e: unknown) {
    message.error(e instanceof Error ? e.message : '导出失败');
  }
}

export function openAuditPurgeModal(opts: {
  folderFilter: string;
  folders: string[];
  onPurged: () => Promise<void>;
}) {
  let pw = '';
  let scope: 'all' | 'older_than_days' = 'older_than_days';
  let targetWs = opts.folderFilter || '';
  Modal.confirm({
    title: '清理旧的活动记录',
    okText: '验证密码并清理',
    okButtonProps: { danger: true },
    cancelText: '取消',
    content: createElement(
      'div',
      { className: 'mb-stack-12' },
      createElement(
        Radio.Group,
        {
          defaultValue: scope,
          onChange: (e) => {
            scope = e.target.value as 'all' | 'older_than_days';
          },
        },
        createElement(Radio, { value: 'older_than_days' }, '清理 7 天前的记录'),
        createElement(Radio, { value: 'all' }, '清空全部记录')
      ),
      createElement(Select, {
        defaultValue: targetWs,
        onChange: (v: unknown) => {
          targetWs = String(v || '');
        },
        options: [
          { value: '', label: '全部项目文件夹' },
          ...opts.folders.map((w) => ({ value: w, label: `仅文件夹：${w}` })),
        ],
      }),
      createElement(Input.Password, {
        placeholder: '请输入管理员密码确认',
        onChange: (e) => {
          pw = e.target.value;
        },
      })
    ),
    onOk: async () => {
      if (!pw) {
        message.error('请输入管理员密码');
        return Promise.reject();
      }
      try {
        const res = await apiFetch<{ deleted_audits: number }>('/api/admin/audits/purge', {
          method: 'POST',
          body: JSON.stringify({
            password: pw,
            scope,
            days: 7,
            workspace: targetWs || undefined,
            include_snapshots: false,
          }),
        });
        message.success(`已清理 ${res.deleted_audits} 条活动记录`);
        await opts.onPurged();
      } catch (e: unknown) {
        message.error(e instanceof Error ? e.message : '清理失败');
        return Promise.reject();
      }
    },
  });
}
