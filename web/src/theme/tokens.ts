import { theme, type ThemeConfig } from 'antd';

export type ThemeMode = 'light' | 'dark' | 'system';
export type ResolvedTheme = 'light' | 'dark';

export const FONT_FAMILY =
  "Inter, 'HarmonyOS Sans SC', 'PingFang SC', 'Microsoft YaHei', system-ui, sans-serif";

export const FONT_FAMILY_CODE =
  "'JetBrains Mono', 'Cascadia Code', Consolas, monospace";

export const LIGHT_TOKENS = {
  colorPrimary: '#4f46e5',
  colorSuccess: '#16a34a',
  colorWarning: '#d97706',
  colorError: '#dc2626',
  colorInfo: '#4f46e5',
  colorBgLayout: '#f7f7f8',
  colorBgContainer: '#ffffff',
  colorBgElevated: '#ffffff',
  colorBorder: '#e4e4e7',
  colorBorderSecondary: '#ececef',
  colorText: '#18181b',
  colorTextSecondary: '#71717a',
  colorTextTertiary: '#a1a1aa',
  colorFillTertiary: '#f4f4f5',
  colorFillSecondary: '#e4e4e7',
  borderRadius: 8,
  borderRadiusLG: 12,
  borderRadiusSM: 6,
  fontFamily: FONT_FAMILY,
  fontFamilyCode: FONT_FAMILY_CODE,
  fontSize: 14,
} as const;

export const DARK_TOKENS = {
  colorPrimary: '#818cf8',
  colorSuccess: '#22c55e',
  colorWarning: '#f59e0b',
  colorError: '#ef4444',
  colorInfo: '#818cf8',
  colorBgLayout: '#0b0b0d',
  colorBgContainer: '#141417',
  colorBgElevated: '#1c1c21',
  colorBorder: '#2e2e35',
  colorBorderSecondary: '#26262b',
  colorText: '#f4f4f5',
  colorTextSecondary: '#a1a1aa',
  colorTextTertiary: '#71717a',
  colorFillTertiary: '#1f1f24',
  colorFillSecondary: '#27272e',
  borderRadius: 8,
  borderRadiusLG: 12,
  borderRadiusSM: 6,
  fontFamily: FONT_FAMILY,
  fontFamilyCode: FONT_FAMILY_CODE,
  fontSize: 14,
} as const;

export function getAntdThemeConfig(resolved: ResolvedTheme): ThemeConfig {
  const isDark = resolved === 'dark';
  const base = isDark ? DARK_TOKENS : LIGHT_TOKENS;

  return {
    algorithm: isDark ? theme.darkAlgorithm : theme.defaultAlgorithm,
    token: {
      ...base,
      boxShadow: 'none',
      boxShadowSecondary: isDark
        ? '0 4px 16px rgba(0, 0, 0, 0.45)'
        : '0 4px 16px rgba(24, 24, 27, 0.08)',
    },
    components: {
      Layout: {
        bodyBg: base.colorBgLayout,
        headerBg: base.colorBgContainer,
        siderBg: base.colorBgContainer,
        headerHeight: 56,
        headerPadding: '0 24px',
      },
      Card: {
        paddingLG: 20,
        borderRadiusLG: 12,
        boxShadowTertiary: 'none',
        colorBorderSecondary: base.colorBorderSecondary,
      },
      Table: {
        headerBg: 'transparent',
        headerColor: base.colorTextSecondary,
        headerSplitColor: 'transparent',
        borderColor: base.colorBorderSecondary,
        cellPaddingBlock: 10,
        cellPaddingInline: 12,
        rowHoverBg: base.colorFillTertiary,
      },
      Menu: {
        itemBg: 'transparent',
        subMenuItemBg: 'transparent',
        itemSelectedBg: isDark ? 'rgba(129, 140, 248, 0.14)' : 'rgba(79, 70, 229, 0.08)',
        itemSelectedColor: base.colorPrimary,
        itemHoverBg: base.colorFillTertiary,
        itemBorderRadius: 8,
        itemMarginInline: 8,
        itemHeight: 38,
      },
      Tag: {
        borderRadiusSM: 6,
        defaultBg: base.colorFillTertiary,
        defaultColor: base.colorTextSecondary,
      },
      Button: {
        borderRadius: 8,
        controlHeight: 34,
        primaryShadow: 'none',
        dangerShadow: 'none',
        defaultShadow: 'none',
      },
      Input: {
        borderRadius: 8,
      },
      Select: {
        borderRadius: 8,
      },
      Segmented: {
        borderRadius: 8,
        trackBg: base.colorFillTertiary,
      },
      Drawer: {
        colorBgElevated: base.colorBgContainer,
      },
      Modal: {
        contentBg: base.colorBgContainer,
        headerBg: base.colorBgContainer,
      },
    },
  };
}
