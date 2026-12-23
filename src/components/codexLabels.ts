/** 设定集共用标签映射：类别 → 中文展示名。 */
import type { CodexCategory } from '../api/types';

export const CATEGORY_LABEL: Record<CodexCategory, string> = {
  character: '角色',
  faction: '势力',
  location: '地点',
  item: '物品',
  creature: '生灵',
  concept: '概念',
};

/** 类别 → 强调色（图谱节点 / 时间轴横条共用，全部走主题数据色 token）。 */
export const CATEGORY_ACCENT: Record<CodexCategory, string> = {
  character: 'var(--color-data-categorical-purple)',
  faction: 'var(--color-data-categorical-blue)',
  location: 'var(--color-data-categorical-teal)',
  item: 'var(--color-data-categorical-orange)',
  creature: 'var(--color-data-categorical-green)',
  concept: 'var(--color-data-categorical-indigo)',
};

/** 关系类型 → 边颜色。 */
export const RELATION_ACCENT: Record<string, string> = {
  kinship: 'var(--color-data-categorical-red)',
  belonging: 'var(--color-data-categorical-blue)',
  alliance: 'var(--color-data-categorical-green)',
  hostile: 'var(--color-data-categorical-orange)',
  social: 'var(--color-data-gray-3)',
};
