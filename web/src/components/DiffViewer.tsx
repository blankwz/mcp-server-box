import { useEffect, useState } from 'react';
import { Button } from 'antd';
import { SnapshotDiffResponse } from '../api';
import { EmptyState, StatusChip } from './ui';

export interface DiffViewerProps {
  data: SnapshotDiffResponse;
}

const INITIAL_DIFF_LINES = 500;

export function DiffViewer({ data }: DiffViewerProps) {
  const [showAll, setShowAll] = useState(false);

  useEffect(() => {
    setShowAll(false);
  }, [data]);

  if (data.is_binary) {
    return (
      <EmptyState
        title="暂不支持二进制 Diff 预览"
        description="二进制文件仍支持安全一键回滚至快照版本"
      />
    );
  }
  if (!data.diff_lines || data.diff_lines.length === 0) {
    return (
      <EmptyState
        title="文件内容无差异"
        description="当前文件内容与该快照版本完全一致"
      />
    );
  }

  const totalLines = data.diff_lines.length;
  const visibleLines =
    showAll || totalLines <= INITIAL_DIFF_LINES
      ? data.diff_lines
      : data.diff_lines.slice(0, INITIAL_DIFF_LINES);
  const hiddenCount = totalLines - visibleLines.length;

  return (
    <div className="mb-stack-12">
      <div className="mb-row-wrap">
        <StatusChip tone="success">+{data.added} 新增</StatusChip>
        <StatusChip tone="danger">-{data.removed} 删除</StatusChip>
        <StatusChip tone={data.current_exists ? 'accent' : 'neutral'}>
          {data.current_exists ? '当前文件存在' : '当前文件已被删除'}
        </StatusChip>
      </div>
      <div className="diff-container">
        {visibleLines.map((line, idx) => {
          const kindClass =
            line.kind === 'add'
              ? 'diff-line-add'
              : line.kind === 'del'
                ? 'diff-line-del'
                : 'diff-line-same';
          const prefix = line.kind === 'add' ? '+' : line.kind === 'del' ? '-' : ' ';
          return (
            <div key={idx} className={`diff-line ${kindClass}`}>
              <span className="diff-ln">{line.old_line ?? ''}</span>
              <span className="diff-ln">{line.new_line ?? ''}</span>
              <span className="diff-sign">{prefix}</span>
              <span>{line.text}</span>
            </div>
          );
        })}
      </div>
      {hiddenCount > 0 && (
        <Button size="small" block onClick={() => setShowAll(true)}>
          展开剩余 {hiddenCount} 行差异（共 {totalLines} 行）
        </Button>
      )}
    </div>
  );
}
