import { Modal } from 'antd';
import styles from './ui/ui.module.css';

export interface ShortcutsModalProps {
  open: boolean;
  onClose: () => void;
}

const isMac =
  typeof navigator !== 'undefined' && /Mac|iPhone|iPad/i.test(navigator.platform || '');
const MOD = isMac ? '⌘' : 'Ctrl';

const GROUPS: Array<{
  title: string;
  items: Array<{ keys: string[]; desc: string }>;
}> = [
  {
    title: '全局与搜索',
    items: [
      { keys: [`${MOD}+K`], desc: '打开命令面板（快速搜索页面、项目与动作）' },
      { keys: ['/'], desc: '聚焦当前页面的列表搜索框' },
      { keys: ['['], desc: '折叠或展开左侧导航栏' },
      { keys: ['?'], desc: '打开本快捷键速查面板' },
    ],
  },
  {
    title: '双键页面跳转（先按 g，再按字母）',
    items: [
      { keys: ['g', 'h'], desc: '前往 首页' },
      { keys: ['g', 'f'], desc: '前往 项目' },
      { keys: ['g', 't'], desc: '前往 任务' },
      { keys: ['g', 'c'], desc: '前往 AI 授权' },
      { keys: ['g', 'p'], desc: '前往 权限方案' },
      { keys: ['g', 'a'], desc: '前往 活动记录' },
      { keys: ['g', 'x'], desc: '前往 插件中心' },
      { keys: ['g', 's'], desc: '前往 设置' },
    ],
  },
  {
    title: '列表与编辑',
    items: [
      { keys: ['j / ↓'], desc: '列表下一项' },
      { keys: ['k / ↑'], desc: '列表上一项' },
      { keys: ['Enter'], desc: '打开当前选中项详情' },
      { keys: ['Alt+← / →'], desc: '在已启用插件之间快速切换' },
      { keys: [`${MOD}+S`], desc: '有未保存改动时立即保存' },
      { keys: [`${MOD}+Enter`], desc: '在演练场或调试弹窗中立即运行/发送' },
      { keys: ['Esc'], desc: '清空搜索框、返回上级或关闭弹窗/抽屉' },
    ],
  },
];

export function ShortcutsModal({ open, onClose }: ShortcutsModalProps) {
  return (
    <Modal
      open={open}
      onCancel={onClose}
      footer={null}
      title="键盘快捷键"
      width={520}
    >
      <div className={styles.shortcutsWrap}>
        {GROUPS.map((group) => (
          <div key={group.title} className={styles.shortcutsGroup}>
            <div className={styles.shortcutsGroupTitle}>{group.title}</div>
            <div className={styles.shortcutsList}>
              {group.items.map((item) => (
                <div key={item.desc} className={styles.shortcutRow}>
                  <span className={styles.shortcutDesc}>{item.desc}</span>
                  <span className={styles.shortcutKeys}>
                    {item.keys.map((k, idx) => (
                      <span key={`${k}-${idx}`} className={styles.shortcutKeySeq}>
                        {idx > 0 && <span className={styles.shortcutThen}>→</span>}
                        <kbd className={styles.searchHintKbd}>{k}</kbd>
                      </span>
                    ))}
                  </span>
                </div>
              ))}
            </div>
          </div>
        ))}
      </div>
    </Modal>
  );
}
