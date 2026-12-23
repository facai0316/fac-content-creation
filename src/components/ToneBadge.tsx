import type { CSSProperties, ReactNode } from 'react';
import { Badge } from '@astryxdesign/core/Badge';

/** Semi 色卡色系：底色取 -2、文字取 -6（RGB 三元组来自 styles/semi-tokens.css）。 */
export type BadgeColor =
  | 'violet'
  | 'blue'
  | 'green'
  | 'amber'
  | 'pink'
  | 'cyan'
  | 'teal'
  | 'orange'
  | 'red';

/** 二次封装 Badge：尺寸/圆角仍走 studio 主题的紧凑口径，颜色改走 Semi 色卡。
    圆角在主题 8px 基础上减半，徽标更利落。 */
export function ToneBadge({ color, label }: { color: BadgeColor; label: ReactNode }) {
  return (
    <Badge
      variant="neutral"
      label={label}
      style={
        {
          backgroundColor: `rgba(var(--semi-${color}-2), 1)`,
          color: `rgba(var(--semi-${color}-6), 1)`,
          borderRadius: 'calc(var(--radius-element) / 2)',
        } as CSSProperties
      }
    />
  );
}
