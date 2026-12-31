import { Button, Modal, Table } from 'antd';
import { CheckOutlined } from '@ant-design/icons';
import { CopyText, FilterBar, StatusChip } from '../../components/ui';
import type { GeminiWebCatalog, GeminiWebModel } from './geminiWebTypes';

interface ModelsModalProps {
  open: boolean;
  onClose: () => void;
  catalog: GeminiWebCatalog | null;
  filteredModels: GeminiWebModel[];
  modelSearch: string;
  modelFilter: 'all' | 'thinking' | 'multimodal';
  defaultModelInput: string;
  onChangeSearch: (v: string) => void;
  onChangeFilter: (v: 'all' | 'thinking' | 'multimodal') => void;
  onSetDefaultModel: (id: string) => void;
  onPickModelForChat: (id: string) => void;
}

export function GeminiWebModelsModal({
  open,
  onClose,
  catalog,
  filteredModels,
  modelSearch,
  modelFilter,
  defaultModelInput,
  onChangeSearch,
  onChangeFilter,
  onSetDefaultModel,
  onPickModelForChat,
}: ModelsModalProps) {
  return (
    <Modal
      open={open}
      onCancel={onClose}
      footer={null}
      width={860}
      title={`实时可用模型目录 (${catalog?.models.length ?? 0})`}
    >
      <div className="mb-stack-12">
        <FilterBar
          searchValue={modelSearch}
          searchPlaceholder="筛选模型 ID 或名称…"
          onSearchChange={onChangeSearch}
          chips={[
            { key: 'all', label: '全部', count: catalog?.models.length ?? 0 },
            {
              key: 'thinking',
              label: '支持思考',
              count: (catalog?.models || []).filter((m) => m.thinking_levels?.length > 0).length,
            },
            {
              key: 'multimodal',
              label: '多模态',
              count: (catalog?.models || []).filter((m) => (m.input_modalities?.length ?? 0) > 1).length,
            },
          ]}
          activeChip={modelFilter}
          onChipChange={(k) => onChangeFilter(k as 'all' | 'thinking' | 'multimodal')}
          hasActiveFilter={modelFilter !== 'all' || Boolean(modelSearch.trim())}
          onClear={() => {
            onChangeFilter('all');
            onChangeSearch('');
          }}
          resultCount={filteredModels.length}
          resultUnit="个模型"
        />
        <Table
          size="small"
          rowKey="id"
          pagination={false}
          dataSource={filteredModels}
          locale={{ emptyText: '暂无可用模型，请先连接 Chrome 插件或启动边车' }}
          columns={[
            {
              title: '模型 ID',
              dataIndex: 'id',
              key: 'id',
              render: (id: string) => <CopyText text={id} mono />,
            },
            { title: '显示名称', dataIndex: 'display_name', key: 'display_name' },
            {
              title: '思考强度',
              dataIndex: 'thinking_levels',
              key: 'thinking_levels',
              render: (levels: string[]) =>
                levels?.length ? (
                  <div className="mb-row-wrap">
                    {levels.map((l) => (
                      <StatusChip key={l} tone="neutral">
                        {l}
                      </StatusChip>
                    ))}
                  </div>
                ) : (
                  <span className="mb-muted">-</span>
                ),
            },
            {
              title: '上下文',
              dataIndex: 'context_window',
              key: 'context_window',
              render: (v: number | null) => (v ? v.toLocaleString() : '默认'),
            },
            {
              title: '操作',
              key: 'actions',
              render: (_: unknown, row: GeminiWebModel) => {
                const isDef = defaultModelInput === row.id;
                return (
                  <div className="mb-row">
                    <Button
                      size="small"
                      type="text"
                      icon={isDef ? <CheckOutlined /> : undefined}
                      disabled={isDef}
                      onClick={() => onSetDefaultModel(row.id)}
                    >
                      {isDef ? '当前默认' : '设为默认'}
                    </Button>
                    <Button
                      size="small"
                      type="link"
                      onClick={() => {
                        onPickModelForChat(row.id);
                        onClose();
                      }}
                    >
                      去对话
                    </Button>
                  </div>
                );
              },
            },
          ]}
        />
      </div>
    </Modal>
  );
}
