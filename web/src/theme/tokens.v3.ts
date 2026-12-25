import { theme, type ThemeConfig } from 'antd';

export type ThemeMode = 'light' | 'dark' | 'system';
export type ResolvedTheme = 'light' | 'dark';

export const FONT_FAMILY =
  "Inter, 'PingFang SC', 'HarmonyOS Sans SC', 'Microsoft YaHei UI', 'Microsoft YaHei', system-ui, sans-serif";

export const FONT_FAMILY_CODE =
  "'JetBrains Mono', 'Cascadia Mono', Consolas, ui-monospace, monospace";

export interface SemanticColorTokens {
  bgApp: string;
  bgSurface: string;
  bgSubtle: string;
  bgMuted: string;
  border: string;
  borderStrong: string;
  text: string;
  textSecondary: string;
  textTertiary: string;
  accent: string;
  accentSolid: string;
  accentSolidHover: string;
  accentSubtle: string;
  onAccent: string;
  success: string;
  warning: string;
  danger: string;
  successText: string;
  warningText: string;
  dangerText: string;
  successSubtle: string;
  warningSubtle: string;
  dangerSubtle: string;
  shadowFloat: string;
}

export const SPACING_SCALE = [4, 8, 12, 16, 20, 24, 32, 48] as const;

export const RADIUS_TOKENS = {
  chip: 4,
  control: 6,
  surface: 10,
} as const;

export const CONTROL_HEIGHTS = {
  sm: 24,
  md: 32,
  lg: 40,
} as const;

export const MOTION_TOKENS = {
  ease: 'cubic-bezier(0.2, 0, 0, 1)',
  fast: '120ms',
  normal: '180ms',
} as const;

export const light: SemanticColorTokens = {
  bgApp: '#f6f7f9',
  bgSurface: '#ffffff',
  bgSubtle: '#f1f2f4',
  bgMuted: '#e9eaee',
  border: '#e4e6ea',
  borderStrong: '#d3d6dc',
  text: '#16181d',
  textSecondary: '#5c6370',
  textTertiary: '#767c87',
  accent: '#4f5bd5',
  accentSolid: '#4f5bd5',
  accentSolidHover: '#424dc4',
  accentSubtle: '#eef0fc',
  onAccent: '#ffffff',
  success: '#16a34a',
  warning: '#d97706',
  danger: '#dc2626',
  successText: '#15803d',
  warningText: '#b45309',
  dangerText: '#c62828',
  successSubtle: 'rgba(22, 163, 74, 0.10)',
  warningSubtle: 'rgba(217, 119, 6, 0.10)',
  dangerSubtle: 'rgba(220, 38, 38, 0.10)',
  shadowFloat: '0 8px 24px rgba(16, 24, 40, 0.12)',
};

export const dark: SemanticColorTokens = {
  bgApp: '#0e0f11',
  bgSurface: '#16171a',
  bgSubtle: '#1d1f23',
  bgMuted: '#26282d',
  border: '#2a2c31',
  borderStrong: '#383b42',
  text: '#ececf0',
  textSecondary: '#a1a6b0',
  textTertiary: '#7d838e',
  accent: '#7c86f0',
  accentSolid: '#5b67e6',
  accentSolidHover: '#6a75ec',
  accentSubtle: '#23264a',
  onAccent: '#ffffff',
  success: '#3ccf7a',
  warning: '#f0b429',
  danger: '#f06363',
  successText: '#3ccf7a',
  warningText: '#f0b429',
  dangerText: '#f06363',
  successSubtle: 'rgba(60, 207, 122, 0.16)',
  warningSubtle: 'rgba(240, 180, 41, 0.16)',
  dangerSubtle: 'rgba(240, 99, 99, 0.16)',
  shadowFloat: '0 8px 24px rgba(0, 0, 0, 0.50)',
};

export function getSemanticTokens(resolved: ResolvedTheme): SemanticColorTokens {
  return resolved === 'dark' ? dark : light;
}

/**
 * Generates the canonical `--mb-*` CSS custom properties (plus transitional legacy aliases
 * derived strictly from the same v3 source so no raw colors exist in CSS files).
 */
export function getCssVariables(resolved: ResolvedTheme): Record<string, string> {
  const t = getSemanticTokens(resolved);

  const mbVars: Record<string, string> = {
    '--mb-bg-app': t.bgApp,
    '--mb-bg-surface': t.bgSurface,
    '--mb-bg-subtle': t.bgSubtle,
    '--mb-bg-muted': t.bgMuted,
    '--mb-border': t.border,
    '--mb-border-strong': t.borderStrong,
    '--mb-text': t.text,
    '--mb-text-secondary': t.textSecondary,
    '--mb-text-tertiary': t.textTertiary,
    '--mb-accent': t.accent,
    '--mb-accent-solid': t.accentSolid,
    '--mb-accent-solid-hover': t.accentSolidHover,
    '--mb-accent-subtle': t.accentSubtle,
    '--mb-on-accent': t.onAccent,
    '--mb-success': t.success,
    '--mb-warning': t.warning,
    '--mb-danger': t.danger,
    '--mb-success-text': t.successText,
    '--mb-warning-text': t.warningText,
    '--mb-danger-text': t.dangerText,
    '--mb-success-subtle': t.successSubtle,
    '--mb-warning-subtle': t.warningSubtle,
    '--mb-danger-subtle': t.dangerSubtle,
    '--mb-shadow-float': t.shadowFloat,

    // Login dark brand pane tokens (always dark app canvas per Section 7.1)
    '--mb-brand-bg': dark.bgApp,
    '--mb-brand-grid': dark.border,
    '--mb-brand-surface': dark.bgSurface,
    '--mb-brand-text': dark.text,
    '--mb-brand-text-secondary': dark.textSecondary,
    '--mb-brand-text-tertiary': dark.textTertiary,
    '--mb-brand-accent': dark.accent,
    '--mb-brand-accent-subtle': dark.accentSubtle,

    // Typography
    '--mb-font-sans': FONT_FAMILY,
    '--mb-font-mono': FONT_FAMILY_CODE,

    // Spacing scale (4 / 8 / 12 / 16 / 20 / 24 / 32 / 48)
    '--mb-space-4': '4px',
    '--mb-space-8': '8px',
    '--mb-space-12': '12px',
    '--mb-space-16': '16px',
    '--mb-space-20': '20px',
    '--mb-space-24': '24px',
    '--mb-space-32': '32px',
    '--mb-space-48': '48px',

    // Radii (4 / 6 / 10 / 50%)
    '--mb-radius-chip': `${RADIUS_TOKENS.chip}px`,
    '--mb-radius-control': `${RADIUS_TOKENS.control}px`,
    '--mb-radius-surface': `${RADIUS_TOKENS.surface}px`,
    '--mb-radius-full': '50%',

    // Control heights
    '--mb-control-sm': `${CONTROL_HEIGHTS.sm}px`,
    '--mb-control-md': `${CONTROL_HEIGHTS.md}px`,
    '--mb-control-lg': `${CONTROL_HEIGHTS.lg}px`,

    // Motion
    '--mb-ease': MOTION_TOKENS.ease,
    '--mb-dur-fast': MOTION_TOKENS.fast,
    '--mb-dur-normal': MOTION_TOKENS.normal,
  };

  // Transitional aliases mapped 1:1 to v3 tokens so un-migrated pages remain consistent
  const compatVars: Record<string, string> = {
    '--bg-layout': t.bgApp,
    '--bg-container': t.bgSurface,
    '--bg-surface': t.bgSurface,
    '--bg-elevated': t.bgSurface,
    '--bg-subtle': t.bgSubtle,
    '--bg-hover': t.bgSubtle,
    '--bg-code': t.bgSubtle,
    '--bg-code-header': t.bgMuted,
    '--bg-frosted': t.bgApp,
    '--surface-pearl': t.bgSurface,
    '--border-primary': t.borderStrong,
    '--border-secondary': t.border,
    '--border-subtle': t.border,
    '--border-default': t.border,
    '--divider-soft': t.border,
    '--text-primary': t.text,
    '--text-secondary': t.textSecondary,
    '--text-tertiary': t.textTertiary,
    '--ink-muted-80': t.textSecondary,
    '--color-primary': t.accent,
    '--color-primary-focus': t.accent,
    '--color-primary-btn': t.accentSolid,
    '--color-primary-bg': t.accentSubtle,
    '--color-success': t.success,
    '--color-success-bg': t.successSubtle,
    '--color-warning': t.warning,
    '--color-warning-bg': t.warningSubtle,
    '--color-error': t.danger,
    '--color-error-bg': t.dangerSubtle,
    '--color-info': t.accent,
    '--color-info-bg': t.accentSubtle,
    '--diff-add-bg': t.successSubtle,
    '--diff-add-text': t.successText,
    '--diff-del-bg': t.dangerSubtle,
    '--diff-del-text': t.dangerText,
    '--login-brand-bg': dark.bgApp,
    '--login-brand-text': dark.text,
    '--login-brand-muted': dark.textSecondary,
    '--login-brand-accent': dark.accent,
    '--font-display': FONT_FAMILY,
    '--font-sans': FONT_FAMILY,
    '--font-mono': FONT_FAMILY_CODE,
    '--radius-none': '0px',
    '--radius-xs': `${RADIUS_TOKENS.chip}px`,
    '--radius-sm': `${RADIUS_TOKENS.control}px`,
    '--radius-md': `${RADIUS_TOKENS.control}px`,
    '--radius-lg': `${RADIUS_TOKENS.surface}px`,
    '--radius-pill': `${RADIUS_TOKENS.control}px`,
  };

  return { ...mbVars, ...compatVars };
}

/**
 * Returns only the canonical `--mb-*` CSS variables for the plugin theme contract (`magpie:theme`).
 */
export function getMbCssVariables(resolved: ResolvedTheme): Record<string, string> {
  const all = getCssVariables(resolved);
  const out: Record<string, string> = {};
  for (const [key, val] of Object.entries(all)) {
    if (key.startsWith('--mb-')) {
      out[key] = val;
    }
  }
  return out;
}

export function applyCssVariables(resolved: ResolvedTheme, target?: HTMLElement): void {
  if (typeof document === 'undefined') return;
  const el = target ?? document.documentElement;
  const vars = getCssVariables(resolved);
  for (const [key, val] of Object.entries(vars)) {
    el.style.setProperty(key, val);
  }
}

export function getAntdThemeConfig(resolved: ResolvedTheme): ThemeConfig {
  const isDark = resolved === 'dark';
  const t = getSemanticTokens(resolved);

  return {
    cssVar: true,
    hashed: false,
    algorithm: isDark ? theme.darkAlgorithm : theme.defaultAlgorithm,
    token: {
      colorPrimary: t.accent,
      colorPrimaryHover: t.accentSolidHover,
      colorPrimaryActive: t.accentSolid,
      colorInfo: t.accent,
      colorLink: t.accent,
      colorLinkHover: t.accentSolidHover,
      colorLinkActive: t.accentSolid,
      colorSuccess: t.success,
      colorWarning: t.warning,
      colorError: t.danger,
      colorBgLayout: t.bgApp,
      colorBgContainer: t.bgSurface,
      colorBgElevated: t.bgSurface,
      colorFillSecondary: t.bgMuted,
      colorFillTertiary: t.bgSubtle,
      colorFillQuaternary: t.bgSubtle,
      colorBorder: t.borderStrong,
      colorBorderSecondary: t.border,
      colorSplit: t.border,
      colorText: t.text,
      colorTextSecondary: t.textSecondary,
      colorTextTertiary: t.textTertiary,
      colorTextQuaternary: t.textTertiary,
      borderRadius: RADIUS_TOKENS.control,
      borderRadiusSM: RADIUS_TOKENS.chip,
      borderRadiusXS: RADIUS_TOKENS.chip,
      borderRadiusLG: RADIUS_TOKENS.surface,
      controlHeight: CONTROL_HEIGHTS.md,
      controlHeightSM: CONTROL_HEIGHTS.sm,
      controlHeightLG: CONTROL_HEIGHTS.lg,
      fontFamily: FONT_FAMILY,
      fontFamilyCode: FONT_FAMILY_CODE,
      fontSize: 14,
      lineHeight: 22 / 14,
      boxShadow: t.shadowFloat,
      boxShadowSecondary: t.shadowFloat,
      boxShadowTertiary: 'none',
      motionDurationFast: MOTION_TOKENS.fast,
      motionDurationMid: MOTION_TOKENS.normal,
      motionEaseInOut: MOTION_TOKENS.ease,
      motionEaseOut: MOTION_TOKENS.ease,
    },
    components: {
      Layout: {
        bodyBg: t.bgApp,
        headerBg: t.bgApp,
        siderBg: t.bgApp,
        headerHeight: 48,
        headerPadding: '0 20px',
      },
      Menu: {
        itemBg: 'transparent',
        subMenuItemBg: 'transparent',
        itemSelectedBg: t.accentSubtle,
        itemSelectedColor: t.accent,
        itemHoverBg: t.bgSubtle,
        itemColor: t.textSecondary,
        itemHoverColor: t.text,
        itemBorderRadius: RADIUS_TOKENS.control,
        itemMarginInline: 8,
        itemMarginBlock: 2,
        itemHeight: 34,
        fontSize: 13,
      },
      Card: {
        headerBg: 'transparent',
        colorBgContainer: t.bgSurface,
        colorBorderSecondary: t.border,
        borderRadiusLG: RADIUS_TOKENS.surface,
        paddingLG: 20,
        boxShadowTertiary: 'none',
      },
      Table: {
        headerBg: 'transparent',
        headerColor: t.textSecondary,
        headerSplitColor: 'transparent',
        borderColor: t.border,
        rowHoverBg: t.bgSubtle,
        rowSelectedBg: t.bgMuted,
        rowSelectedHoverBg: t.bgMuted,
        cellPaddingBlock: 9,
        cellPaddingInline: 12,
        cellFontSize: 13,
      },
      Button: {
        colorPrimary: t.accentSolid,
        colorPrimaryHover: t.accentSolidHover,
        colorPrimaryActive: t.accentSolid,
        primaryColor: t.onAccent,
        borderRadius: RADIUS_TOKENS.control,
        borderRadiusSM: RADIUS_TOKENS.control,
        borderRadiusLG: RADIUS_TOKENS.control,
        controlHeight: CONTROL_HEIGHTS.md,
        controlHeightSM: CONTROL_HEIGHTS.sm,
        controlHeightLG: CONTROL_HEIGHTS.lg,
        fontSize: 13,
        fontSizeLG: 14,
        primaryShadow: 'none',
        dangerShadow: 'none',
        defaultShadow: 'none',
        defaultBg: t.bgSurface,
        defaultColor: t.text,
        defaultBorderColor: t.borderStrong,
        defaultHoverBg: t.bgSubtle,
        defaultHoverColor: t.text,
        defaultHoverBorderColor: t.borderStrong,
      },
      Input: {
        borderRadius: 8,
        borderRadiusSM: RADIUS_TOKENS.control,
        borderRadiusLG: RADIUS_TOKENS.surface,
        controlHeight: CONTROL_HEIGHTS.md,
        controlHeightSM: CONTROL_HEIGHTS.sm,
        controlHeightLG: CONTROL_HEIGHTS.lg,
        colorBgContainer: t.bgSurface,
        colorBorder: t.borderStrong,
        activeBorderColor: t.accent,
        hoverBorderColor: t.accent,
        activeShadow: `0 0 0 2px ${t.accentSubtle}`,
        fontSize: 13,
      },
      InputNumber: {
        borderRadius: 8,
        borderRadiusSM: RADIUS_TOKENS.control,
        borderRadiusLG: RADIUS_TOKENS.surface,
        controlHeight: CONTROL_HEIGHTS.md,
        controlHeightSM: CONTROL_HEIGHTS.sm,
        controlHeightLG: CONTROL_HEIGHTS.lg,
        colorBgContainer: t.bgSurface,
        colorBorder: t.borderStrong,
        activeBorderColor: t.accent,
        hoverBorderColor: t.accent,
        activeShadow: `0 0 0 2px ${t.accentSubtle}`,
        fontSize: 13,
      },
      Select: {
        borderRadius: 8,
        borderRadiusSM: RADIUS_TOKENS.control,
        borderRadiusLG: RADIUS_TOKENS.surface,
        controlHeight: CONTROL_HEIGHTS.md,
        controlHeightSM: CONTROL_HEIGHTS.sm,
        controlHeightLG: CONTROL_HEIGHTS.lg,
        colorBgContainer: t.bgSurface,
        colorBorder: t.borderStrong,
        hoverBorderColor: t.accent,
        activeBorderColor: t.accent,
        activeOutlineColor: t.accentSubtle,
        optionSelectedBg: t.accentSubtle,
        fontSize: 13,
      },
      Segmented: {
        borderRadius: RADIUS_TOKENS.control,
        borderRadiusSM: RADIUS_TOKENS.chip,
        borderRadiusXS: RADIUS_TOKENS.chip,
        trackBg: t.bgMuted,
        itemSelectedBg: t.bgSurface,
        itemSelectedColor: t.text,
        itemColor: t.textSecondary,
        itemHoverColor: t.text,
        controlHeight: CONTROL_HEIGHTS.md,
        controlHeightSM: CONTROL_HEIGHTS.sm,
      },
      Tag: {
        borderRadiusSM: RADIUS_TOKENS.chip,
        defaultBg: t.bgSubtle,
        defaultColor: t.textSecondary,
      },
      Drawer: {
        colorBgElevated: t.bgSurface,
        paddingLG: 20,
      },
      Modal: {
        contentBg: t.bgSurface,
        headerBg: t.bgSurface,
        borderRadiusLG: RADIUS_TOKENS.surface,
      },
      Tabs: {
        fontSize: 14,
        itemColor: t.textSecondary,
        itemSelectedColor: t.text,
        itemHoverColor: t.text,
        inkBarColor: t.accent,
        horizontalItemPadding: '10px 0',
        horizontalItemGutter: 24,
      },
    },
  };
}
