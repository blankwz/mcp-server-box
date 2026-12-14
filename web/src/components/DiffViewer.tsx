import React from 'react';
import { Empty, Space, Tag } from 'antd';
import { SnapshotDiffResponse } from '../api';

interface Props {
  data: SnapshotDiffResponse;
}

export const DiffViewer: React.FC<Props> = ({ data }) => {
  if (data.is_binary) {
    return <Empty description="二进制文件暂不支持文本 Diff 预览，但仍可安全一键回滚" />;
  }
  if (!data.diff_lines || data.diff_lines.length === 0) {
    return <Empty description="当前文件内容与快照完全一致（无差异）" />;
  }

  return (
    <Space direction="vertical" size="small" style={{ width: '100%' }}>
      <Space size={8}>
        <Tag color="green">+{data.added} 新增</Tag>
        <Tag color="red">-{data.removed} 删除</Tag>
        <Tag color={data.current_exists ? 'blue' : 'default'}>
          {data.current_exists ? '当前文件存在' : '当前文件已被删除'}
        </Tag>
      </Space>
      <div
        style={{
          fontFamily: 'ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace',
          fontSize: 12,
          lineHeight: 1.6,
          border: '1px solid #e8e8e8',
          borderRadius: 6,
          overflow: 'auto',
          maxHeight: 460,
          background: '#fafafa',
        }}
      >
        {data.diff_lines.map((line, idx) => {
          const isAdd = line.kind === 'add';
          const isDel = line.kind === 'del';
          const bg = isAdd ? '#f6ffed' : isDel ? '#fff1f0' : 'transparent';
          const color = isAdd ? '#135200' : isDel ? '#a8071a' : '#262626';
          const prefix = isAdd ? '+' : isDel ? '-' : ' ';
          return (
            <div
              key={idx}
              style={{
                display: 'flex',
                background: bg,
                color,
                minHeight: 20,
              }}
            >
              <span
                style={{
                  width: 44,
                  flexShrink: 0,
                  textAlign: 'right',
                  paddingRight: 8,
                  color: '#8c8c8c',
                  userSelect: 'none',
                  borderRight: '1px solid #f0f0f0',
                }}
              >
                {line.old_line ?? ''}
              </span>
              <span
                style={{
                  width: 44,
                  flexShrink: 0,
                  textAlign: 'right',
                  paddingRight: 8,
                  color: '#8c8c8c',
                  userSelect: 'none',
                  borderRight: '1px solid #f0f0f0',
                }}
              >
                {line.new_line ?? ''}
              </span>
              <span style={{ padding: '0 10px', whiteSpace: 'pre' }}>
                {prefix} {line.text}
              </span>
            </div>
          );
        })}
      </div>
    </Space>
  );
};
