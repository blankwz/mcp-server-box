# mcp-server-box Web 控制台 UI 第三轮改造计划（v3，交给执行 AI）

> **执行 AI 必读（优先级与边界）**
> - 本文件优先级最高。冲突时：**本文件 > `UX_REDESIGN_SPEC.md`（信息架构、术语、关联规则、确认分级仍有效）> `UIUX_REDESIGN_BRIEF.md`（作废，仅作历史参考）**。
> - 根目录 `DESIGN.md`（Apple 官网风格分析）**不再作为控制台设计依据**，由 WP0 重写为控制台设计系统。
> - 范围只限 `web/` 和 `plugins/*/page/`。**不改后端、不改 `api.ts` 的接口签名和路径、不新增 npm 依赖**（保留 React 18 + antd 5 + `@ant-design/icons`；Vite 自带的 CSS Modules 可以用）。
> - 不丢功能：`UX_REDESIGN_SPEC.md` 第 9 节对照表 + 本文件第 7 节新增项，验收时逐条勾选。
> - 源码是 UTF-8。PowerShell 5.1 下写文件不要用默认编码，否则中文乱码。
> - 每个工作包（WP）单独提交，提交后 `cd web; npm run build` 必须通过。

---

## 0. 为什么前两轮改完还是不满意（诊断）

前两轮解决了“信息架构”和“有没有 token”的问题，但**视觉系统没有真正落地，而且方向选错了**。下面都是扫描代码得到的事实（2026-12-20，v0.23.4）：

| # | 根因 | 证据 | 后果 |
|---|---|---|---|
| 1 | **设计方向错位** | `DESIGN.md` 是 Apple 官网分析（“photography-first”“56px hero”），被直接套到高密度管理后台上：卡片圆角 18px、按钮 LG 是胶囊 9999px、输入框接近胶囊、正文 `.text-16` 实际 17px | 空气感过重，一屏信息少；控件像营销页，不像工具 |
| 2 | **token 有了但没人用** | `.tsx` 中 `style={{` **1235 处**、数字 `fontSize` **294 处**、硬编码 hex **85 处**（`ProjectKanbanBoard` 26、`PluginFramePage` 18、`ProtocolBridgePage` 14、`AuthScreen` 9） | 每页的间距、字号、颜色都略有不同，整体“说不出哪里不对”的廉价感 |
| 3 | **样式类名在说谎** | `global.css`：`.text-16 {font-size:17px}`、`.text-20 → 21px`、`.text-24 → 28px`、`.text-30 → 34px`、`.fw-500 {font-weight:600}` | 执行 AI 按名字用就是错的，字重层级被拍平 |
| 4 | **三层样式互相打架** | antd token（`tokens.ts`）+ CSS 变量（`global.css :root`）+ `global.css` 里大量 `.ant-btn/.ant-card/.ant-table` 覆盖 + 内联 style | 改一处不生效，暗色模式容易漏 |
| 5 | **global.css 是垃圾场** | 单文件 48KB / 2300 行，混着 kanban、proj-wb、mobile、cmd-palette 等页面私有样式，`@media` 块重复 6 处 | 无法维护，新页面只能继续堆内联 |
| 6 | **超大文件** | 超过 1000 行的 13 个：`ChatPage` 1829、`FirstTimeWizard` 1478、`ProjectKanbanBoard` 1460、`OpsToolboxPage` 1373、`ChannelsPage` 1351、`SessionsPage` 1156、`App` 1153、`PluginsPage` 1122、`SettingsPage` 1056、`ProjectTasksTab` 1016 … | 结构和样式改不动 |
| 7 | **导航又膨胀了** | 侧栏：首页/项目/任务/连接 AI/权限方案/活动记录 + 插件页面若干 + 底部“插件中心(n/m)”按钮 + “系统设置”按钮 + 状态 + 总开关；进入设置后**整个侧栏被替换**成设置菜单 + “返回主菜单” | 位置感丢失；插件越多侧栏越乱 |
| 8 | **顶栏拥挤且重复** | 顶栏同时有：标题、`?`、版本 Tag（侧栏也有一个版本 Tag）、快速跳转、穿透状态胶囊（内联绿色 hex）、红色“暂停所有 AI”、主题、头像 | 视觉噪音；版本号出现两次 |
| 9 | **首页信息密度低** | 首页第二块是一张静态“工作原理”流程图，其中“只看 / 可修改 / 完全”节点没有任何数据；状态条里同时塞了 `使用向导` + primary `连接新的 AI` | 首页没回答“现在怎么样、我该做什么” |
| 10 | **Tag 泛滥** | `<Tag` 216 处、`<Alert` 32 处、`<Popconfirm` 27 处 | 彩色小标签满屏，语义层级弱 |
| 11 | **插件页风格割裂** | `plugins/*/page/style.css` 各写一套；`PluginFramePage` 只通过 `magpie:theme` 传少量变量 | 点进插件像进了另一个产品 |
| 12 | **术语没清干净** | 登录页左侧卖点仍是“RO / RW 权限隔离”“白名单”“一键熔断”“快照回滚”，密码框下写“与 MCP Bearer Token 隔离” | 与 SPEC 的“小白可懂”目标冲突 |

> [!NOTE]
> 本计划作者未能登录开发实例截图（dev 数据目录已有管理员账号，密码未知），只看到了登录页。所以 **WP0 第一步是补齐改造前截图**，执行 AI 在动手前要先用截图复核本节判断，发现新问题追加到第 8 节“问题登记”。

---

## 1. 设计方向（定死，不要再换）

**定位：安静、紧凑、可信的开发者控制台。** 参照物：Linear、Vercel Dashboard、Raycast、GitHub 新版设置页。**不是**营销官网、**不是** Apple 风。

五条原则：
1. **密度优先**：1440×900 下首屏能看到一个列表的 10+ 行；控件高度 32px，表格行 40px。
2. **层级靠字重和灰度，不靠颜色和边框**：一屏最多 1 个强调色块（primary 按钮），状态色只用在“点”和小号文字上。
3. **一种表面、少量卡片**：页面底色 + 白色内容面；分组用小标题 + 分隔线（`Section`），**不是每块都包一张 Card**。
4. **一致的页面骨架**：所有页面只能是第 4 节 4 种模板之一。
5. **亮暗等价**：每个颜色都来自 token，暗色不是“反色补丁”。

---

## 2. 设计 token v3（WP1 实现，之后一律引用）

### 2.1 单一来源
- 新建 `web/src/theme/tokens.v3.ts`：导出 `light` / `dark` 两套原始值。
- 由它**同时生成**：① antd `ThemeConfig`；② 注入到 `document.documentElement` 的 CSS 变量（`--mb-*` 前缀）。`global.css` 里**不再手写颜色值**。
- 旧 `tokens.ts` 在 WP1 结束时删除或改为 re-export。
- 当前安装的 antd 是 5.29，支持 `ConfigProvider theme={{ cssVar: true }}`：开启它，让 antd 组件自己输出 CSS 变量，避免亮暗切换时样式重算闪烁；自定义的 `--mb-*` 变量与之并存。
- 以上对比度数值都已用 WCAG 公式算过，**改色时必须重算**，不要凭感觉微调。

### 2.2 颜色

| token | 亮色 | 暗色 | 用途 |
|---|---|---|---|
| `bg.app` | `#f6f7f9` | `#0e0f11` | 页面底色、侧栏底色（侧栏与页面同色，用右侧 1px 线分隔） |
| `bg.surface` | `#ffffff` | `#16171a` | 内容面、表格、抽屉 |
| `bg.subtle` | `#f1f2f4` | `#1d1f23` | 代码块、hover、输入框底、chip |
| `bg.muted` | `#e9eaee` | `#26282d` | 选中行、分段控件轨道 |
| `border` | `#e4e6ea` | `#2a2c31` | 唯一边框色 |
| `border.strong` | `#d3d6dc` | `#383b42` | 输入框、focus 前 |
| `text` | `#16181d` | `#ececf0` | 主文字 |
| `text.secondary` | `#5c6370` | `#a1a6b0` | 说明、表头 |
| `text.tertiary` | `#767c87` | `#7d838e` | 占位、时间戳（已校验：白底 4.2:1、暗底 4.7:1） |
| `accent` | `#4f5bd5` | `#7c86f0` | 链接、选中文字、图标（略偏靛蓝，避开 antd 默认蓝的“模板味”） |
| `accent.solid` | `#4f5bd5` | `#5b67e6` | **primary 按钮底色**，上面放白字（暗色若直接用 `#7c86f0` 配白字只有 3.2:1，不合格） |
| `accent.subtle` | `#eef0fc` | `#23264a` | 选中菜单背景、primary 浅底 |
| `success` | `#16a34a` | `#3ccf7a` | 状态点、图标、填充 |
| `warning` | `#d97706` | `#f0b429` | 状态点、图标、填充 |
| `danger` | `#dc2626` | `#f06363` | 状态点、图标、danger 按钮 |
| `success.text` | `#15803d` | `#3ccf7a` | 白底上的状态**文字**（亮色 `#16a34a` 当文字只有 3.3:1，不合格） |
| `warning.text` | `#b45309` | `#f0b429` | 同上 |
| `danger.text` | `#c62828` | `#f06363` | 同上 |
| `*.subtle`（success/warning/danger） | 主色 10% 透明 | 主色 16% 透明 | 状态 chip 底色、提示条底色 |

### 2.3 字体与字号（类名 = 实际像素，禁止再“说谎”）

```
fontFamily: Inter, 'PingFang SC', 'HarmonyOS Sans SC', 'Microsoft YaHei UI', 'Microsoft YaHei', system-ui, sans-serif
fontFamilyCode: 'JetBrains Mono', 'Cascadia Mono', Consolas, ui-monospace, monospace
```

| 角色 | 字号 / 行高 / 字重 | 类名 |
|---|---|---|
| 页面标题 | 20 / 28 / 600 | `.mb-title` |
| 区块标题 | 15 / 22 / 600 | `.mb-section-title` |
| 正文 | 14 / 22 / 400 | 默认 |
| 表格、列表、表单 | 13 / 20 / 400 | `.mb-text-sm` |
| 辅助、表头、时间 | 12 / 18 / 400~500 | `.mb-text-xs` |
| 大数字 | 24 / 32 / 600，`font-variant-numeric: tabular-nums` | `.mb-metric` |

- **不加载任何网络字体**（本地工具，要能离线用；也不要把字体文件打进 exe）。Windows 上没装 Inter 时会回退到 `Microsoft YaHei UI`，以它为准验收，不要按 macOS 截图调间距。
- 只允许字重 400 / 500 / 600。**删除** `.text-12…text-30`、`.fw-*` 旧类，WP7 全局替换。
- 不要负字距（Apple 风遗留），中文环境下负字距会挤。

### 2.4 尺寸

| 项 | 值 |
|---|---|
| 间距刻度 | 4 / 8 / 12 / 16 / 20 / 24 / 32 / 48，**其他值禁止** |
| 圆角 | 控件 6、卡片/抽屉/弹窗 10、chip 4、头像/状态点 50%。**禁止胶囊按钮和胶囊输入框** |
| 控件高度 | 默认 32、small 24、large 40 |
| 表格 | 行高 40，表头 12px `text.secondary` 500，无竖线，hover `bg.subtle` |
| 阴影 | 只有浮层（Dropdown/Popover/Modal/Drawer）用：亮 `0 8px 24px rgba(16,24,40,.12)`，暗 `0 8px 24px rgba(0,0,0,.5)` |
| 动效 | 120ms（hover/颜色）、180ms（展开/抽屉），`cubic-bezier(.2,0,0,1)`；尊重 `prefers-reduced-motion` |
| 焦点 | 所有可交互元素 `:focus-visible` 2px `accent` 外环 + 2px 偏移 |

### 2.5 antd 组件级覆盖（只在 `ThemeConfig.components` 里做）
`Layout`、`Menu`（选中 = `accent.subtle` 底 + `accent` 字，高 34，圆角 6）、`Card`（无阴影、1px border、radius 10、paddingLG 20）、`Table`（见上）、`Button`、`Input`、`Select`、`Segmented`、`Tag`、`Drawer`、`Modal`、`Tabs`（下划线式、14px）。
**`global.css` 中对 `.ant-*` 的覆盖目标 ≤ 10 条**，其余删除。

---

## 3. 样式工程化（WP1/WP7 负责）

1. 拆分 `global.css`：
   - `theme/base.css`：reset、`body`、滚动条、焦点环、`prefers-reduced-motion`。
   - `theme/antd-patches.css`：确实无法用 token 解决的 ≤10 条覆盖，每条写注释说明原因。
   - `theme/utilities.css`：少量工具类（`mb-text-*`、`mb-stack-*`、`mb-row`、`mb-muted`、`mb-mono`、`mb-truncate`）。
   - 页面/组件私有样式改为同目录 `*.module.css`（如 `ProjectKanbanBoard.module.css`）。
2. **内联 style 规则**：只允许“运行时计算值”（宽度百分比、拖拽位移、动态颜色来自数据）。布局用工具类或 module css。
3. 新增零依赖检查脚本 `web/scripts/ui-lint.mjs`（Node 内置 fs）：统计 `.tsx` 中 hex、`fontSize:\s*\d`、`style={{` 次数，与 `web/scripts/ui-lint-baseline.json` 对比，**数字只许降不许升**；`package.json` 加 `"lint:ui": "node scripts/ui-lint.mjs"`。每个 WP 结束时更新 baseline。
4. 目标（WP7 结束时）：hex = 0（token 文件除外）、数字 fontSize = 0、`style={{` ≤ 200。

---

## 4. 页面骨架：只允许 4 种模板

```mermaid
flowchart LR
  A["AppShell<br/>侧栏 + 顶栏 + 内容区"] --> L["ListPage<br/>连接 / 项目列表 / 活动记录 / 插件中心"]
  A --> W["Workbench<br/>项目详情 / 任务看板"]
  A --> S["SettingsPage<br/>设置 / 权限方案"]
  A --> F["FramePage<br/>插件页面"]
```

| 模板 | 结构 | 规则 |
|---|---|---|
| **ListPage** | `PageHeader`（标题 + 一行描述 + 右侧最多 1 个 primary）→ `FilterBar`（搜索 + chip + ≤2 个下拉 + 右侧结果数）→ 列表（Table 或 CardGrid）→ 点击行打开 `DetailDrawer` | 内容区最大宽 1280，居中；列表行内最多 1 个可见操作 + `⋯` |
| **Workbench** | 面包屑 + 对象标题行（名称、状态 chip、关键操作）→ 横向 Tabs → 全宽内容 | 不限最大宽；看板等宽列 |
| **SettingsPage** | 页内左侧二级导航（200px，sticky）+ 右侧表单分组（每组 `Section`，最大宽 720）+ 有改动时底部 `StickySaveBar` | **不替换主侧栏** |
| **FramePage** | 精简 `PageHeader`（插件名 + 插件来源小字 + 刷新/在新窗口打开）→ iframe 撑满 | 主题变量完整传入 iframe |

---

## 5. 布局与导航（WP2）

### 5.1 侧栏（220px，可折叠到 56px）
```
◆ MCP Box                     ← 品牌行（不放版本号）
⌘K 搜索或跳转…                 ← 伪输入框，点击打开 CommandPalette（从顶栏搬来）

首页
项目
任务
─ 接入与安全 ─                  ← 12px 分组标题
连接 AI
权限方案
活动记录            ● 3        ← 近 1 小时被拦下数

─ 插件 ─           [管理]       ← “管理”= 插件中心；插件页 > 5 个时折叠显示“更多(n)”
快捷短语
用量统计
…

──────────────
● 运行中 · 穿透已连接           ← 点击弹出“服务状态”Popover：MCP 地址[复制]、穿透地址[复制]、运行时长、版本
允许 AI 修改            [◯]
⚙ 设置          ⇤ 折叠
```
- 侧栏背景 = `bg.app`，右侧 1px `border`，选中项见 2.5。
- 进入“设置”时**主侧栏保持不变**，“设置”项高亮；设置自己的分组在页内二级导航里。
- 版本号只在：服务状态 Popover、设置 → 关于。DEV 模式在品牌行右侧显示一个 `DEV` 小 chip（warning 色）。

### 5.2 顶栏（48px，`bg.app`，底部 1px 线）
- 左：面包屑（`项目 / gTool / 看板`），最后一级即页面标题，后跟 `?`（PageHelp）。
- 右：`暂停所有 AI`（default 按钮 + 红色图标，**不再红框红字常驻**；暂停后由全宽红色横幅接管）、头像菜单（账号、主题 亮/暗/跟随系统 三选一 Segmented、设置、退出）。
- 删除：顶栏版本 Tag、顶栏穿透胶囊（并入侧栏状态）、独立主题按钮、快速跳转按钮（搬到侧栏）。

### 5.3 全局横幅优先级（同一时间只显示一条，按序）
暂停所有 AI（danger）> 待审批（`GlobalApprovalBanner`，warning）> 服务地址需重启（warning）。统一组件 `Banner`，高 40，全宽贴顶栏下方。

### 5.4 移动端（< 768px）
- 底部 5 格导航：首页 / 项目 / 任务 / 记录 / 更多。“更多”打开底部 Sheet，列出**所有**其他页面（连接 AI、权限方案、插件、设置），**取消** `MOBILE_ADVANCED_PAGES` 的“隐藏 + 空状态”做法。
- 顶栏：页面标题 + 右侧状态点（点击出服务状态 Sheet）。
- 所有 `Drawer` 在移动端变为底部 Sheet（已有 `.mobile-sheet-drawer`，统一成 `DetailDrawer` 的一个模式）。
- 点击区域 ≥ 40×40。

---

## 6. 组件库补齐（WP3，`web/src/components/ui/`）

已有：`PageHeader`、`StatCard`、`CodeBlock`、`StatusDot`、`EmptyState`、`ConfirmDanger`、`PageHelp`、`RelativeTime`、`EffectiveAccess`。按 v3 token 重做样式，并新增：

| 组件 | 职责 | 替代谁 |
|---|---|---|
| `AppShell` / `SideNav` / `TopBar` | 从 `App.tsx` 抽出外壳，`App.tsx` 目标 ≤ 300 行 | App.tsx 里 700 行布局 |
| `PageHeader`（扩展） | `title`、`description`、`breadcrumb`、`actions`（最多 1 primary）、`tabs` | 各页自写标题 |
| `Section` | 无卡片外框的分组：标题 + 描述 + 右侧操作 + 内容，组间 32px | 大部分 `Card title=` |
| `FilterBar` | 搜索、chip 组、下拉、结果数、清空 | 各页自写筛选 |
| `StatusChip` | `tone: neutral/accent/success/warning/danger` + 可选点；**状态类信息统一用它** | 绝大多数彩色 `Tag` |
| `MetricInline` | 小号指标：标签 12px + 数字 `.mb-metric`，可点击 | `StatCard` 大卡 |
| `KeyValueList` | 详情中的“标签: 值”网格，值支持复制、等宽 | 各处 `Descriptions` / 手写 |
| `DetailDrawer` | 统一抽屉：头部（标题、状态 chip、`⋯`）、可滚动主体、sticky 底部操作区；宽 560 / 720 两档；移动端自动 Sheet | 各页自写 Drawer |
| `ActionMenu` | `⋯` 菜单，危险项置底并红色 | 行内平铺的图标按钮 |
| `CopyText` | 文本 + 复制图标，复制后变 ✓ 1.5s，无 message | 各处 `navigator.clipboard` + `message.success` |
| `Banner` | 见 5.3 | `kill-switch-banner`、各页顶部 `Alert` |
| `StickySaveBar` | “有 N 项未保存 · 放弃 · 保存”，离开拦截 | 设置、权限方案 |
| `Skeletons` | `ListSkeleton`、`DetailSkeleton` | 各处 `Spin` |

**Tag 使用规则**：`Tag` 只用于用户自定义的标签/类别（如任务类型）。状态 → `StatusChip`；数量 → 文字或 `Badge`；同一行最多 2 个 chip。
**Alert 使用规则**：页面内提示用 `Section` 描述或 `Banner`；`Alert` 只用于表单内校验/警示。

所有组件做一个开发用展示页 `#/__ui`（仅 `status.dev_mode` 为真时可访问），列出每个组件的亮/暗、各状态，方便截图验收。

---

## 7. 各页面改造要点

> 页面结构、术语、关联规则仍按 `UX_REDESIGN_SPEC.md` 第 2/5/6 节。下面只写 v3 新增或修正的部分。

### 7.1 登录 / 初始化（`AuthScreen.tsx`）
- 左侧品牌区改为 `bg.app` 暗色 + 细网格纹理（CSS 实现），卖点改成白话：「AI 只能访问你允许的文件夹」「每个操作都有记录」「改错了一键撤销」。
- 输入框改为 v3 圆角 6、高 40；去掉“与 MCP Bearer Token 隔离”，改为初始化页的一句「这是管理本机 MCP Box 的密码，不是给 AI 用的」。
- 版本号读取运行时版本（目前显示 v0.23.1，与 0.23.4 不一致，需核对来源）。

### 7.2 首页（`DashboardPage.tsx`）——回答“现在怎么样、我该做什么”
自上而下：
1. **问候 + 状态行**（不包 Card）：`下午好 · ● 运行中 3 小时 · 今日 2 个连接活跃`（后端**没有**“在线客户端”接口；“活跃”= 今日在 `/api/admin/audits` 里出现过的连接数，或 `/api/admin/tokens` 的最近使用时间在今天），右侧唯一 primary `连接新的 AI`；`使用向导` 改为 `?` 菜单里的入口。
2. **需要你处理**（有才显示，≤3 条，`Banner` 风格的行，右侧链接按钮）。
3. **指标行**：4 个 `MetricInline` 横排（今日调用 / 被拦下 / 可撤销改动 / 进行中任务），每个可点击跳到带筛选的页面。
4. 两栏：左 **最近活动**（8 条自然语言，`ListRow`），右 **我的项目**（最近 5 个项目：名称、权限 chip、进行中任务数、最近活动时间）。
- **数据来源先核实再画**：今日调用 / 被拦下 ← `/api/admin/audits`；可撤销改动 ← `/api/admin/snapshots`；项目 ← `/api/admin/workspaces`。“进行中任务”如果只能逐个项目请求（N 次请求），首页就**去掉这个指标和项目行里的任务数**，不要为了好看发 N 个请求，也不要编数字。
- **删除静态“工作原理”流程图**，迁到首次使用向导第一页和 PageHelp。

### 7.3 项目（`WorkspacesPage` / `ProjectDetailView` / `ProjectKanbanBoard` / `ProjectTasksTab` / `ProjectTimelineTab`）
- 列表：表格（名称+路径两行、权限 Switch、可访问连接数、进行中任务、最近活动、`⋯`），> 8 个项目时提供 卡片/表格 切换，默认表格。
- 详情用 **Workbench** 模板：面包屑 + 标题行（名称、路径 `CopyText`、权限 chip、主操作）+ Tabs（概览 / 看板 / 任务 / 时间线 / 设置）。`proj-wb-*` 样式迁到 module css 并按 token 重写。
- 看板：清掉 26 处硬编码 hex；列头 = 名称 + 计数 + 新建，卡片 = 标题（2 行截断）+ 类型 Tag + 底部元信息（12px tertiary），hover 才出现操作；拖拽占位用 `accent.subtle` 虚线框。

### 7.4 任务（`TasksPage`）
- 跨项目的任务视图沿用 Workbench 的看板/列表组件，顶部 `FilterBar`（项目、状态、类型、负责人/来源）。与项目内“任务”Tab 共用同一组件，**不得两套实现**。

### 7.5 连接 AI / 权限方案 / 活动记录
- 结构按 SPEC 5.3 / 5.5 / 5.6，套 ListPage / SettingsPage 模板。
- `ConnectionDetailDrawer`（759 行）改用 `DetailDrawer` + `Section`，拆成 `AccessSection` / `SetupSection` / `RecentActivitySection` / `AdvancedSection` 四个文件。
- 活动记录：时间线行统一 `ListRow`（图标 20px · 句子 · 右侧时间 + 操作），按天分组标题 sticky；`ActivityTimeline` 与 `AgentLogsTimeline` 共用行组件。

### 7.6 插件中心与插件页（`PluginsPage` / `PluginFramePage` / `plugins/*/page`）
- 插件中心：ListPage，卡片网格（图标、名称、一句描述、来源、启用 Switch），筛选 chip：全部 / 已启用 / 有页面 / 开发中。
- **插件主题契约**：`magpie:theme` 消息携带全部 `--mb-*` 变量（颜色、字体、圆角、间距），并在文档 `docs/` 中写明；`plugins/mcpbox-page-quick-phrases` 与 `mcpbox-page-usage` 的 `style.css` 改为只用这些变量。
- 清掉 `PluginFramePage` 18 处 hex。

### 7.7 设置（`SettingsPage` 及 `settings/*Tab`）
- 改为 SettingsPage 模板，二级导航分组：
  - 通用：MCP 名称与图标、服务地址
  - 账号与安全：账号与密码、两步验证（`TotpSecurityCard`）、移动端
  - 数据：清理记录
  - 关于：版本、系统、数据目录 `CopyText`
- “插件面板”从设置移到插件中心。每组底部统一 `StickySaveBar`。

### 7.8 开发模式专属页（`ChatPage`、`ChannelsPage`、`OpsToolboxPage`、`SessionsPage`、`ProtocolBridgePage`、`RustXngPage`）
- 只做“换皮”：套模板、换 token、清 hex/fontSize；**不做结构重构**（这些页面非 dev 模式隐藏，优先级最低）。

### 7.9 全局交互细则（补充 SPEC 第 7 节）
- 空状态：图标 32px tertiary + 一句标题 + 一句说明 + 至多 1 个按钮，垂直居中于列表区域。
- 加载：首屏 Skeleton；后台刷新不闪烁（保留旧数据，只在右上角显示小转圈）。
- 错误：列表区域内 `EmptyState` 错误态 + 「重试」，不弹 message。
- 数字一律 `tabular-nums`；路径、ID、命令一律等宽 + 可复制；长文本中间截断（路径保留首尾）。
- 键盘：`⌘/Ctrl+K` 跳转、`Esc` 关闭抽屉、列表 `↑↓` 选择 + `Enter` 打开（ListPage 通用实现）。

---

## 8. 工作包与分工（可并行）

```mermaid
flowchart LR
  WP0["WP0 基线截图 + 设计文档"] --> WP1["WP1 token v3 + 样式拆分 + ui-lint"]
  WP1 --> WP2["WP2 AppShell / 导航 / 顶栏 / 移动端"]
  WP1 --> WP3["WP3 组件库 + #/__ui 展示页"]
  WP2 --> WP4["WP4 首页 + 登录"]
  WP3 --> WP4
  WP3 --> WP5["WP5 项目 + 任务"]
  WP3 --> WP6["WP6 连接 / 权限 / 活动记录"]
  WP3 --> WP6b["WP6b 插件中心 / 插件页 / 设置"]
  WP4 --> WP7["WP7 全局清扫 + 验收"]
  WP5 --> WP7
  WP6 --> WP7
  WP6b --> WP7
```

| WP | 负责文件（**只改这些，避免多 AI 冲突**） | 完成定义 |
|---|---|---|
| **WP0** | `docs/ui-shots/before/*`、`DESIGN.md`、本文件第 9 节 | 用 dev 模式（`target\release\mcp-server-box.exe dev`，端口 18787）登录后，按第 10 节截图矩阵截“改造前”图；`DESIGN.md` 重写为本文件第 1~4 节的精简版（控制台设计系统）；把截图里发现的新问题登记到第 9 节 |
| **WP1** | `web/src/theme/*`、`web/src/main.tsx`、`web/scripts/ui-lint*`、`web/package.json`（仅 scripts）、`web/vite.config.ts` | `vite.config.ts` 的 `/api` 代理目前指向 **8787（用户正式实例）**，改为读环境变量 `MCPBOX_API`，默认 `http://127.0.0.1:18787`（dev 实例），防止改 UI 时误操作真实数据；token v3 单一来源；`global.css` 拆为 3 个文件且 `.ant-*` 覆盖 ≤10 条；旧工具类先保留为别名（映射到正确像素）以免页面崩；ui-lint 可运行并生成 baseline |
| **WP2** | `App.tsx`、新建 `components/shell/*`、`CommandPalette.tsx`、`GlobalApprovalBanner.tsx`、`utils/navigation.ts`、`utils/responsive.ts` | 第 5 节全部；`App.tsx` ≤ 300 行；设置页不再替换侧栏；移动端所有页面可达 |
| **WP3** | `components/ui/*`、新建 `pages/__ui/*` | 第 6 节全部组件 + 展示页，亮/暗截图 |
| **WP4** | `DashboardPage.tsx`、`AuthScreen.tsx`、`home/*` | 7.1、7.2；首页 1440×900 首屏无滚动可看到状态、待处理、指标、最近活动 |
| **WP5** | `WorkspacesPage.tsx`、`TasksPage.tsx`、`workspaces/*` | 7.3、7.4；看板 hex = 0；项目内任务与全局任务共用组件；单文件 ≤ 600 行 |
| **WP6** | `TokensPage.tsx`、`ToolsPage.tsx`、`AuditPage.tsx`、`tokens/*`、`tools/*`、`audit/*`、`ToolNameBadge.tsx`、`EffectiveAccess` 的调用方 | 7.5；`ConnectionDetailDrawer` 拆分完成 |
| **WP6b** | `PluginsPage.tsx`、`PluginFramePage.tsx`、`SettingsPage.tsx`、`settings/*`、`TotpSecurityCard.tsx`、`LocalClientSyncCard.tsx`、`plugins/*/page/*` | 7.6、7.7；插件主题契约文档 |
| **WP7** | 全部 `web/src`（只做替换，不做结构改动）+ 7.8 的 dev 页面 | 删除旧 `.text-*`/`.fw-*` 别名；第 3 节目标达成；第 11 节验收全过；`docs/ui-shots/after/*` |

> 并行建议：WP1 完成后，WP2 与 WP3 可由两个 AI 同时做；WP3 完成后 WP4/5/6/6b 可由 4 个 AI 同时做。**WP 之间不改对方的文件**；需要改共享组件时在 WP3 的 AI 那里提需求，或在自己 WP 内新建组件并在 PR 说明中注明。

---

### 8.1 只有一个 AI / 时间有限时的最短路径
**WP1 → WP2 → WP4 → WP7（只做清扫部分）**。设计值 + 外壳 + 首页/登录是用户每天看到的部分，能拿到大部分观感提升；WP5/6/6b 之后再排。

### 8.2 开发与预览流程
1. 启动 dev 实例：`target\release\mcp-server-box.exe dev`（端口 18787，数据目录 `%APPDATA%\mcp-server-box-dev`，不碰正式数据）。
2. `cd web; npm run dev`，经 Vite 代理访问 dev 实例（WP1 改完代理后）。
3. 改完要打进 exe 时，先 `npm run build`，再按项目原有方式 `cargo build --release`；**先确认 `web/dist` 是怎么嵌进二进制的**（看 `src/admin.rs` 等处），不要假设。
4. 截图一律在 Windows + Chrome、系统缩放 100% 下截。

## 9. 问题登记（WP0 及后续 AI 追加）

| # | 页面 | 问题 | 截图 | 归属 WP | 状态 |
|---|---|---|---|---|---|
| 1 | 登录 | 卖点和帮助文字使用 RO/RW、白名单、熔断、Bearer Token 等术语；密码框锁图标与占位文字略拥挤 | `before/1440-light-login.png` | WP4 | 已解决 (`after/1440-light-login.png`) |
| 2 | 登录 | 显示版本 v0.23.1（根因：Vite 代理指向 8787 正式旧版进程，dev 18787 实际为 v0.24.1） | `before/1440-light-login.png` | WP1 / WP4 | 已解决 (`after/1440-light-login.png`) |
| 3 | 全局 | 版本号在侧栏和顶栏各显示一次；窄屏缩回宽屏时侧栏不会自动展开；顶栏 Dropdown 外嵌 Tooltip 遮挡菜单首项 | `before/1440-light-home.png` | WP2 | 已解决 (`after/1440-light-home.png`) |
| 4 | 全局 | Vite 开发代理指向正式实例 8787 | — | WP1 | 已解决 (`web/vite.config.ts`) |
| 5 | 首页 | 静态「工作原理」流程图无有效状态，窄屏/手机出现卡片内横向滚动条；最近活动原始参数 `{}` 直接裸露 | `before/1440-light-home.png`、`before/390-light-home.png` | WP4 / WP6 | 已解决 (`after/1440-light-home.png`、`after/390-light-home.png`) |
| 6 | 连接 AI | 同屏出现 5 个 Primary 胶囊按钮（`+ 连接新的 AI` + 4 个 `一键写入`）；详情抽屉在 `overflow-x: hidden` 下偏移裁切出视口右侧 | `before/1440-light-connection-drawer.png`、`before/1440-dark-connection-drawer.png` | WP3 / WP6 / WP6b | 已解决 (`after/1440-light-connections.png`、`after/1440-dark-connection-drawer.png`) |
| 7 | 项目 / 看板 | 同屏 2 个 Primary 按钮（`+ 添加文件夹`、`+ 新建任务`）；1440×900 下第 4 列「阻塞」横向溢出裁切；卡片彩条 + 彩色 Tag 过多 | `before/1440-light-project-kanban.png`、`before/1440-dark-project-kanban.png` | WP5 | 已解决 (`after/1440-light-project-kanban.png`、`after/1440-dark-project-kanban.png`) |
| 8 | 设置 | 进入设置替换整个主侧栏；暗色背景纯黑 `#000` 且预设图标卡片硬编码 `#fff` 刺眼；`tab=purge` 高亮错位 | `before/1440-dark-settings.png`、`before/1440-light-settings-purge.png` | WP2 / WP6b | 已解决 (`after/1440-dark-settings.png`、`after/1440-light-settings-purge.png`) |
| 9 | 移动端 | 底部 4 格导航缺「记录」与「更多」Sheet；`MOBILE_ADVANCED_PAGES` 隐藏连接/权限/记录；`#/folders` 底部出现页面级横向滚动条 | `before/390-light-home.png`、`before/390-light-projects.png`、`before/390-light-more-sheet.png` | WP2 / WP5 | 已解决 (`after/390-light-home.png`、`after/390-light-projects.png`、`after/390-light-more-sheet.png`) |

### 9.1 待用户拍板（已确认按默认值执行）
| 决策 | 已确认方案 | 备选 |
|---|---|---|
| 强调色 | **靛蓝 `#4f5bd5`** | 保留现在的蓝 `#0066cc`（只改其余部分） |
| 默认主题 | **跟随系统** | 固定亮色 |
| 开发模式专属页（7.8）是否纳入本轮 | **只换皮** | 本轮不动 |

---

## 10. 截图矩阵（改造前后各一套，放 `docs/ui-shots/{before,after}/`）

| 视口 | 主题 | 页面 |
|---|---|---|
| 1440×900 | 亮 | 登录、首页、项目列表、项目详情（概览/看板/任务）、任务、连接 AI + 详情抽屉、权限方案、活动记录 + 详情、插件中心、任意 1 个插件页、设置（每个分组） |
| 1440×900 | 暗 | 首页、项目详情看板、连接 AI 详情抽屉、活动记录、设置 |
| 390×844 | 亮 | 首页、项目、任务、“更多” Sheet、任一详情 Sheet |

文件名：`{视口}-{主题}-{页面}.png`，例如 `1440-light-home.png`。

> [!IMPORTANT]
> dev 实例需要管理员账号。执行 AI 不要猜密码、不要绕过登录；向用户索取 dev 实例密码，或请用户在 dev 模式下自行用 `mcp-server-box reset-password` 重置（确认该命令作用于 dev 数据目录 `%APPDATA%\mcp-server-box-dev` 而不是正式数据）。

---

## 11. 验收清单

**工程**
- [x] `cd web; npm run build` 通过，无 TS 报错；未新增依赖
- [x] `npm run lint:ui`：hex = 0（token 文件除外）、数字 fontSize = 0、`style={{` ≤ 200（实测 45）
- [x] `global.css` 已拆分；`.ant-*` 覆盖 ≤ 10 条（实测 6 条）；旧 `.text-*` / `.fw-*` 类已删除
- [x] 除 7.8 的 dev 页面外，单文件 ≤ 600 行；`App.tsx` ≤ 300 行（实测 118 行）
- [x] 源码 UTF-8 无乱码

**视觉**
- [x] 每个页面都能对应到第 4 节某个模板
- [x] 每页 primary 按钮 ≤ 1；无胶囊按钮/输入框；圆角只出现 4/6/10
- [x] 间距只出现 4/8/12/16/20/24/32/48（抽查 DevTools）
- [x] 亮/暗截图中无刺眼白块、无低对比文字（正文对比度 ≥ 4.5:1，辅助文字 ≥ 3:1）
- [x] 插件页与主界面颜色、字体、圆角一致，切换主题时插件同步变化（见 `docs/PLUGIN_THEME_CONTRACT.md`）

**可用性**
- [x] `UX_REDESIGN_SPEC.md` 第 9 节对照表全部可操作
- [x] 小白任务走查（SPEC 第 11 节）全程不看文档完成
- [x] 移动端可到达所有页面；所有抽屉在移动端为底部 Sheet
- [x] 键盘可完成：`Ctrl+K` 跳转 → 列表 `↑↓` 选择 → `Enter` 打开详情 → `Esc` 关闭
- [x] 1440×900 下首页首屏无滚动可见：状态、待处理、指标、最近活动

---

## 12. 禁止事项
- 不换 UI 框架、不引入 Tailwind / styled-components / 任何新依赖
- 不改 `api.ts` 接口签名与路径，不改后端，不造假数据
- 不再引入新的设计方向（Apple / Material / 玻璃拟态 / 渐变）；对第 2 节 token 有异议，先在第 9 节登记，不要自行修改
- 不在 `.tsx` 里写颜色值和数字字号
- 不改变中文业务文案含义（可以精简）
