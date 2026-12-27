import { defineTheme } from '@astryxdesign/core/theme';
import { butterTheme } from './butter/butterTheme';

/**
 * 写作台主题：以 butter（奶油黄 + 品牌蓝）为底座，只保留四类应用语义色
 * 和外壳 AppBar 颜色。蓝=当前、浅蓝=选中、紫=用户；主按钮跟随 butter accent。
 */
export const studioTheme = defineTheme({
  name: 'studio',
  extends: butterTheme,
  /* 小号控件（按钮/胶囊）整体收紧：butter 的 32px 偏大，统一降到 28px。
     同族覆盖必须走 tokens（butter 已在 tokens 声明该 token）。 */
  tokens: {
    '--size-element-sm': '28px',
  },
  localTokens: {
    '--color-current': ['#2563eb', '#7aa7ff'],
    '--color-selected': ['#e3efff', '#243b57'],
    '--color-user': ['#f3e3ff', '#3d2a49'],
    // 外壳：磨砂底板由原生窗口（tauri.conf.json 的 windowEffects）提供，
    // AppBar 用 Semi 色卡的强对比重点色：light 深紫（violet-9 底 + violet-0 图标），
    // dark 奶橘（orange-3 底 + orange-9 图标）。
    // 值为 semi 基础色原值（src/styles/semi-tokens.css）的 hex 写法。
    '--color-appbar': ['#281475', '#fdc165'], // semi-violet-9 / semi-orange-3
    '--color-appbar-icon': ['#f3edf9', '#541d00'], // semi-violet-0 / semi-orange-9
    '--color-appbar-icon-muted': ['#f3edf99e', '#541d009e'],
    '--color-appbar-selected': ['#f3edf92e', '#541d0024'],
    /* AppBar 阴影：几何参数沿用 --shadow-low（0 2px 4px / 0 4px 8px），颜色
       用 appbar 底色系列：light 紫系（violet-9 #281475）、dark 橙棕系
       （orange-9 #541d00），alpha 40%/55%。模式切换只包在颜色位上——
       light-dark() 不能包裹整个 box-shadow 值，否则声明非法、阴影消失。 */
    '--shadow-appbar':
      '0 2px 4px light-dark(#28147566, #541d0066), 0 4px 8px light-dark(#2814758c, #541d008c)',
    /* 发丝线/分隔线：奶油色，深色下降低透明度避免刺眼。 */
    '--color-line': ['#f7f0decc', '#f1e9d64d'],
    /* 6px 内边距 + 32px 图标按钮 → 44px 栏宽，四周留白一致。 */
    '--size-appbar': '44px',
  },
  components: {
    /* Badge 收紧到最小并去掉胶囊圆角：与按钮/输入等元素同用 --radius-element，
       高度和内边距降到 spacing 尺度的最小档（butter 的 30px 胶囊偏大）。 */
    badge: {
      base: {
        height: 'var(--spacing-4)',
        paddingInline: 'var(--spacing-1-5)',
        borderRadius: 'var(--radius-element)',
      },
    },
    /* Banner 状态面改用 Semi 色卡：亮色底 xxx-0、文字 xxx-6；暗色底改
       xxx-8 的 30% 透明淡染，让深色底板透出来（与右栏提案卡同一处理），
       文字 xxx-6 档。info 弃用 butter 的蓝色，改走 violet。 */
    banner: {
      'status:info': {
        '--color-info-muted': 'light-dark(#f3edf9, rgba(var(--semi-violet-8), 0.3))',
        '--color-on-info-muted': 'light-dark(#572fb3, #a288df)',
      },
      'status:success': {
        '--color-success-muted': 'light-dark(#ecf7ec, rgba(var(--semi-green-8), 0.3))',
        '--color-on-success-muted': 'light-dark(#30953b, #7fd184)',
      },
      'status:warning': {
        '--color-warning-muted': 'light-dark(#fefbeb, rgba(var(--semi-amber-8), 0.3))',
        '--color-on-warning-muted': 'light-dark(#c88a0f, #f7db7a)',
      },
      'status:error': {
        '--color-error-muted': 'light-dark(#fef2ed, rgba(var(--semi-red-8), 0.3))',
        '--color-on-error-muted': 'light-dark(#d52515, #fd9983)',
      },
    },
  },
});

export default studioTheme;
