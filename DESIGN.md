# mcp-server-box 控制台设计系统（v3）

> 本文档为 `mcp-server-box` Web 管理控制台与内置插件页面的唯一视觉与样式规范（同步自 `docs/UI_REFRESH_PLAN_v3.md` 第 1~4 节）。

---

## 1. 设计方向与五条原则

**定位：安静、紧凑、可信的开发者控制台。**
参照物：Linear、Vercel Dashboard、Raycast、GitHub 新版设置页。**不是**营销官网、**不是**摄影展陈式页面。

1. **密度优先**：`1440×900` 下首屏可见列表 `10+` 行；默认控件高 `32px`，表格行高 `40px`。
2. **层级靠字重与灰度，不靠颜色与边框**：一屏最多 `1` 个强调色块（Primary 按钮）；状态色只用于状态点与小号语义文字。
3. **一种表面、少量卡片**：应用底色（`bg.app`）+ 内容表面（`bg.surface`）；区块分组优先使用无边框标题 + 分隔线（`Section`），不把每一块都包进 `Card`。
4. **一致的页面骨架**：全站所有页面必须归属第 4 节的 4 种页面模板之一。
5. **亮暗等价**：所有颜色均来自语义 Token，亮色与暗色各自独立满足 WCAG 对比度（正文 ≥ `4.5:1`，辅助文字 ≥ `3:1`），严禁“反色补丁”与内联硬编码色值。

---

## 2. 设计 Token v3

### 2.1 单一来源架构
- **唯一真源**：`web/src/theme/tokens.v3.ts` 导出 `light` / `dark` 两套语义 Token。
- **双通道输出**：
  1. 生成 Ant Design `ThemeConfig`（开启 `cssVar: true`，避免亮暗切换闪烁）；
  2. 同步注入 `document.documentElement` 的 `--mb-*` CSS 变量，并通过 `magpie:theme` 消息完整同步给插件 `iframe`。
- 全局与组件样式文件禁止手写裸色值。

### 2.2 颜色规范

| Token | CSS 变量 | 亮色 | 暗色 | 用途 |
|---|---|---|---|---|
| `bg.app` | `--mb-bg-app` | `#f6f7f9` | `#0e0f11` | 页面底色、侧栏底色（侧栏与页面同色，右侧 `1px` 分隔线） |
| `bg.surface` | `--mb-bg-surface` | `#ffffff` | `#16171a` | 内容表面、表格、抽屉、弹窗 |
| `bg.subtle` | `--mb-bg-subtle` | `#f1f2f4` | `#1d1f23` | 代码块、悬浮态、输入框底、中性 Chip |
| `bg.muted` | `--mb-bg-muted` | `#e9eaee` | `#26282d` | 选中行、分段控件轨道 |
| `border` | `--mb-border` | `#e4e6ea` | `#2a2c31` | 标准 `1px` 边框与分隔线 |
| `border.strong` | `--mb-border-strong` | `#d3d6dc` | `#383b42` | 表单控件边框、强调边框 |
| `text` | `--mb-text` | `#16181d` | `#ececf0` | 主文字 |
| `text.secondary` | `--mb-text-secondary` | `#5c6370` | `#a1a6b0` | 说明文字、表头 |
| `text.tertiary` | `--mb-text-tertiary` | `#767c87` | `#7d838e` | 占位符、时间戳、次级元信息 |
| `accent` | `--mb-accent` | `#4f5bd5` | `#7c86f0` | 链接、选中文字、强调图标 |
| `accent.solid` | `--mb-accent-solid` | `#4f5bd5` | `#5b67e6` | Primary 按钮实心底色（配 `#ffffff` 白字） |
| `accent.subtle` | `--mb-accent-subtle` | `#eef0fc` | `#23264a` | 选中导航背景、强调浅底 |
| `success` | `--mb-success` | `#16a34a` | `#3ccf7a` | 成功状态点、图标、填充 |
| `warning` | `--mb-warning` | `#d97706` | `#f0b429` | 警告状态点、图标、填充 |
| `danger` | `--mb-danger` | `#dc2626` | `#f06363` | 危险状态点、图标、Danger 按钮 |
| `success.text` | `--mb-success-text` | `#15803d` | `#3ccf7a` | 表面上的成功状态文字 |
| `warning.text` | `--mb-warning-text` | `#b45309` | `#f0b429` | 表面上的警告状态文字 |
| `danger.text` | `--mb-danger-text` | `#c62828` | `#f06363` | 表面上的危险状态文字 |
| `success.subtle` | `--mb-success-subtle` | `rgba(22, 163, 74, 0.10)` | `rgba(60, 207, 122, 0.16)` | 成功 Chip / 横幅底色 |
| `warning.subtle` | `--mb-warning-subtle` | `rgba(217, 119, 6, 0.10)` | `rgba(240, 180, 41, 0.16)` | 警告 Chip / 横幅底色 |
| `danger.subtle` | `--mb-danger-subtle` | `rgba(220, 38, 38, 0.10)` | `rgba(240, 99, 99, 0.16)` | 危险 Chip / 横幅底色 |

### 2.3 字体与排版（类名与像素严格一致）

- **正文字体栈**（离线优先，不加载网络字体）：
  `Inter, 'PingFang SC', 'HarmonyOS Sans SC', 'Microsoft YaHei UI', 'Microsoft YaHei', system-ui, sans-serif`
- **等宽字体栈**：
  `'JetBrains Mono', 'Cascadia Mono', Consolas, ui-monospace, monospace`
- **字重范围**：仅允许 `400` / `500` / `600`，禁止负字距（`letter-spacing < 0`）。
- **数字排版**：所有统计数字、计数、耗时、版本号启用 `font-variant-numeric: tabular-nums`。

| 角色 | 字号 / 行高 / 字重 | 工具类 |
|---|---|---|
| 页面标题 | `20px` / `28px` / `600` | `.mb-title` |
| 区块标题 | `15px` / `22px` / `600` | `.mb-section-title` |
| 默认正文 | `14px` / `22px` / `400` | 默认（或 `.mb-text-md`） |
| 表格、列表、表单项 | `13px` / `20px` / `400` | `.mb-text-sm` |
| 辅助说明、表头、时间戳 | `12px` / `18px` / `400~500` | `.mb-text-xs` |
| 指标大数字 | `24px` / `32px` / `600` (`tabular-nums`) | `.mb-metric` |

### 2.4 尺寸、圆角、阴影与动效

| 维度 | 规范值 |
|---|---|
| **间距刻度** | `4` / `8` / `12` / `16` / `20` / `24` / `32` / `48` px（禁止任意非刻度像素） |
| **圆角** | 控件 `6px`；卡片 / 抽屉 / 弹窗 `10px`；Chip `4px`；头像 / 状态点 `50%`。**严禁胶囊按钮与胶囊输入框** |
| **控件高度** | Small `24px`；Default `32px`；Large `40px` |
| **表格** | 行高 `40px`；表头 `12px`、`text.secondary`、`500` 字重；无竖向分割线；悬浮底色 `bg.subtle` |
| **阴影** | 平面卡片零阴影；仅浮层（Dropdown / Popover / Modal / Drawer）使用：亮色 `0 8px 24px rgba(16,24,40,0.12)`，暗色 `0 8px 24px rgba(0,0,0,0.5)` |
| **动效** | 颜色与悬浮 `120ms`；展开与抽屉 `180ms`；曲线 `cubic-bezier(0.2, 0, 0, 1)`；严格遵守 `prefers-reduced-motion` |
| **键盘焦点** | 所有可交互元素 `:focus-visible` 显示 `2px solid var(--mb-accent)` 外环，`outline-offset: 2px` |

### 2.5 Ant Design 组件定制边界
- 所有 `Layout`、`Menu`、`Card`、`Table`、`Button`、`Input`、`Select`、`Segmented`、`Tag`、`Drawer`、`Modal`、`Tabs` 的视觉定制统一收敛在 `ThemeConfig.components`。
- 全局样式对 `.ant-*` 的补丁规则严格控制在 `≤ 10` 条以内，且每条必须注释原因。

---

## 3. 样式工程化约束

1. **三层全局样式文件**：
   - `web/src/theme/base.css`：基础重置、`body`、滚动条、`:focus-visible` 焦点环、`prefers-reduced-motion`。
   - `web/src/theme/antd-patches.css`：无法通过 antd Token 表达的 `≤ 10` 条补丁。
   - `web/src/theme/utilities.css`：排版与布局原子工具类（`.mb-title`、`.mb-text-*`、`.mb-stack-*`、`.mb-row`、`.mb-muted`、`.mb-mono`、`.mb-truncate` 等）。
2. **组件与页面私有样式**：一律采用同目录 CSS Modules（`*.module.css`），不向全局空间倾倒私有选择器。
3. **内联 `style={{}}` 规则**：仅允许运行时动态计算值（如进度宽度百分比、拖拽坐标、后端返回的数据色）。静态布局与字号一律走工具类或 CSS Modules。
4. **门禁脚本（`npm run lint:ui`）**：在 `.tsx`（除 `tokens.v3.ts`）中保持硬编码 Hex 色值 = `0`、数字 `fontSize` = `0`、`style={{` 总数 `≤ 200`。

---

## 4. 四种标准页面模板

全站页面必须使用以下 4 种骨架之一：

| 模板 | 适用页面 | 标准结构与约束 |
|---|---|---|
| **ListPage** | 连接 AI、项目列表、活动记录、插件中心 | `PageHeader`（标题 + 一行描述 + 右侧至多 1 个 Primary 按钮）→ `FilterBar`（搜索 + Chip + ≤2 个下拉 + 结果计数）→ 列表（`Table` 或 `CardGrid`）→ 点击行打开 `DetailDrawer`。内容区最大宽 `1280px` 居中；行内最多 `1` 个可见操作 + `⋯` 菜单。 |
| **Workbench** | 项目详情、任务看板 | 面包屑 + 对象标题行（名称、路径/元信息、状态 `StatusChip`、主操作）→ 横向 `Tabs` → 全宽工作区（看板等宽列）。不限最大宽。 |
| **SettingsPage** | 系统设置、权限方案 | 页内左侧二级导航（`200px` sticky，**不替换应用主侧栏**）+ 右侧分组表单（每组使用 `Section`，表单区最大宽 `720px`）+ 未保存改动时底部固定 `StickySaveBar`。 |
| **FramePage** | 插件扩展页 | 精简 `PageHeader`（插件名称 + 来源说明 + 刷新/新窗口打开）→ `iframe` 撑满剩余高度，完整注入 `--mb-*` 主题变量。 |

### 语义组件使用红线
- **Tag vs StatusChip**：`Tag` 仅用于用户自定义的分类标签（如任务类型）；所有状态信息一律使用 `StatusChip`（`neutral` / `accent` / `success` / `warning` / `danger`），单行最多 `2` 个 Chip。
- **Banner vs Alert**：全局与页顶通知统一使用 `Banner`（同一时刻按优先级只展示最高一条）；区块说明写在 `Section` 描述里；`Alert` 仅用于表单内部的即时校验或风险提示。
