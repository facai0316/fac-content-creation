import { defineTheme } from '@astryxdesign/core/theme';
import { neutralTheme } from '@astryxdesign/theme-neutral/built';

/**
 * 写作台主题：以 neutral 为底座，只改四类语义色。
 * 蓝=当前、浅蓝=选中、紫=用户、绿=创建；其余保持近白灰阶。
 */
export const studioTheme = defineTheme({
  name: 'studio',
  extends: neutralTheme,
  tokens: {
    // 蓝：当前（导航、页签、焦点）
    '--color-accent': ['#2563eb', '#7aa7ff'],
    '--color-on-accent': ['#ffffff', '#0b1220'],
    '--color-text-accent': ['#1d4ed8', '#9cc0ff'],
    '--color-icon-accent': ['#2563eb', '#9cc0ff'],
  },
  localTokens: {
    '--color-current': ['#2563eb', '#7aa7ff'],
    '--color-selected': ['#e3efff', '#243b57'],
    '--color-user': ['#f3e3ff', '#3d2a49'],
    '--color-create': ['#15803d', '#4ade80'],
    '--color-create-hover': ['#166534', '#22c55e'],
    '--color-on-create': ['#ffffff', '#06210f'],
    // 外壳：毛玻璃底板 + 黑色 AppBar，两片都浮在底板之上。
    '--color-glass': ['#ececefd9', '#202023d9'],
    '--color-glass-border': ['#ffffffcc', '#ffffff1f'],
    '--color-appbar': ['#171719', '#101012'],
    '--color-appbar-icon': ['#ffffff', '#ffffff'],
    '--color-appbar-icon-muted': ['#ffffffa6', '#ffffff8f'],
    '--color-appbar-selected': ['#ffffff26', '#ffffff1f'],
    '--blur-glass': '20px',
    '--size-appbar': '64px',
  },
  components: {
    // 绿=创建：主按钮统一表示“新建 / 添加 / 保存”。
    button: {
      'variant:primary': {
        backgroundColor: 'var(--color-create)',
        color: 'var(--color-on-create)',
        ':hover': { backgroundColor: 'var(--color-create-hover)' },
      },
    },
  },
});

export default studioTheme;
