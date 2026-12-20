# Plugin Theme Contract (`magpie:theme` v3)

`mcp-server-box` 控制台在加载沙箱页面插件（`magpie.page` 与 `magpie.panels`）时，通过 `_magpie/bridge.js` 与 `postMessage` 向插件 `<iframe>` 实时同步宿主主题与全部 **Console Design System v3** 设计变量（`--mb-*`）。

当用户在宿主顶栏切换 **浅色 / 深色 / 跟随系统** 时，宿主会立即向所有已挂载插件发送最新的 `magpie:theme` 消息，插件页面无需刷新即可无闪烁同步外观。

---

## 1. 消息结构

```json
{
  "type": "magpie:theme",
  "theme": {
    "dark": false,
    "lang": "zh",
    "tokens": {
      "--mb-bg-app": "#f6f7f9",
      "--mb-bg-surface": "#ffffff",
      "--mb-bg-subtle": "#f1f2f4",
      "--mb-bg-muted": "#e9eaee",
      "--mb-border": "#e4e6ea",
      "--mb-border-strong": "#d3d6dc",
      "--mb-text": "#16181d",
      "--mb-text-secondary": "#5c6370",
      "--mb-text-tertiary": "#767c87",
      "--mb-accent": "#4f5bd5",
      "--mb-accent-solid": "#4f5bd5",
      "--mb-accent-solid-hover": "#424dc4",
      "--mb-accent-subtle": "#eef0fc",
      "--mb-on-accent": "#ffffff",
      "--mb-success": "#16a34a",
      "--mb-warning": "#d97706",
      "--mb-danger": "#dc2626",
      "--mb-success-text": "#15803d",
      "--mb-warning-text": "#b45309",
      "--mb-danger-text": "#c62828",
      "--mb-success-subtle": "rgba(22, 163, 74, 0.10)",
      "--mb-warning-subtle": "rgba(217, 119, 6, 0.10)",
      "--mb-danger-subtle": "rgba(220, 38, 38, 0.10)",
      "--mb-shadow-float": "0 8px 24px rgba(16, 24, 40, 0.12)",
      "--mb-font-sans": "Inter, 'PingFang SC', 'HarmonyOS Sans SC', 'Microsoft YaHei UI', 'Microsoft YaHei', system-ui, sans-serif",
      "--mb-font-mono": "'JetBrains Mono', 'Cascadia Mono', Consolas, ui-monospace, monospace",
      "--mb-space-4": "4px",
      "--mb-space-8": "8px",
      "--mb-space-12": "12px",
      "--mb-space-16": "16px",
      "--mb-space-20": "20px",
      "--mb-space-24": "24px",
      "--mb-space-32": "32px",
      "--mb-space-48": "48px",
      "--mb-radius-chip": "4px",
      "--mb-radius-control": "6px",
      "--mb-radius-surface": "10px",
      "--mb-radius-full": "50%",
      "--mb-control-sm": "24px",
      "--mb-control-md": "32px",
      "--mb-control-lg": "40px",
      "--mb-ease": "cubic-bezier(0.2, 0, 0, 1)",
      "--mb-dur-fast": "120ms",
      "--mb-dur-normal": "180ms",
      "bg": "#f6f7f9",
      "fg": "#16181d",
      "surface": "#ffffff",
      "surface-2": "#f1f2f4",
      "border": "#e4e6ea",
      "accent": "#4f5bd5",
      "muted": "#5c6370",
      "danger": "#dc2626",
      "ok": "#16a34a"
    }
  }
}
```

`_magpie/bridge.js` 收到 `magpie:theme` 后会自动将：
- 以 `--` 开头的键名（所有 `--mb-*`）原样写入 `document.documentElement.style`；
- 其余兼容键名加上 `--magpie-` 前缀写入（如 `--magpie-bg`、`--magpie-surface`），保证社区旧版 Magpie 插件开箱兼容；
- 同步更新 `<html data-theme="light|dark" style="color-scheme: light|dark">`。

---

## 2. 插件样式编写规范

1. **只使用 `--mb-*` 变量，禁止硬编码颜色或圆角**：
   - 画布背景：`var(--mb-bg-app)`
   - 卡片容器：`background: var(--mb-bg-surface); border: 1px solid var(--mb-border); border-radius: var(--mb-radius-surface);`
   - 次级底色块：`var(--mb-bg-subtle)`
   - 正文 / 辅助 / 弱提示文字：`var(--mb-text)` / `var(--mb-text-secondary)` / `var(--mb-text-tertiary)`
   - 主操作色：`background: var(--mb-accent-solid); color: var(--mb-on-accent);`
2. **圆角只允许三档**：
   - 标签/徽章：`var(--mb-radius-chip)`（4px，禁止胶囊 `999px`）
   - 按钮/输入框/分段控件：`var(--mb-radius-control)`（6px）
   - 卡片/表格外框：`var(--mb-radius-surface)`（10px）
3. **间距与排版**：
   - 间距使用 `var(--mb-space-4)` ~ `var(--mb-space-48)`。
   - 字重仅使用 `400`、`500`、`600`；所有数字与表格指标统一开启 `font-variant-numeric: tabular-nums`。
4. **JavaScript 监听主题变化（可选）**：
   ```js
   await magpie.ready;
   magpie.onTheme((theme) => {
     // 如使用 Canvas / SVG 图表，可读取 theme.tokens['--mb-accent'] 重绘
   });
   ```
