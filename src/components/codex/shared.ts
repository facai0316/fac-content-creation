/** 设定集页共用：章号解析、生效区间标签、枚举展示名。 */
import type { Chapter, CodexFact, CodexRelation, CodexState, CodexThread } from '../../api/types';

/** 章节 id → 第几章（orderIndex + 1，与界面展示口径一致）。 */
export function chapterNoOf(chapters: Chapter[], chapterId: string | null): number | null {
  if (!chapterId) return null;
  const found = chapters.find((chapter) => chapter.id === chapterId);
  return found ? found.orderIndex + 1 : null;
}

/** 章节区间 → 展示标签：「第 N 章起」「第 N–M 章」「全书生效」。 */
export function intervalLabel(
  chapters: Chapter[],
  fromChapterId: string | null,
  toChapterId: string | null,
): string {
  const from = chapterNoOf(chapters, fromChapterId);
  const to = chapterNoOf(chapters, toChapterId);
  if (from != null && to != null) return `第 ${from}–${to} 章`;
  if (from != null) return `第 ${from} 章起`;
  if (to != null) return `至第 ${to} 章`;
  return '全书生效';
}

export const FACT_FACET_LABEL: Record<string, string> = {
  identity: '身份',
  appearance: '外貌',
  habit: '习惯',
  ability: '能力',
  travel: '行踪',
  daily: '日常',
  detail: '细节',
  rule: '规则',
};

export const FACT_FACETS = Object.keys(FACT_FACET_LABEL);

export const STATE_KEY_LABEL: Record<string, string> = {
  location: '位置',
  possession: '持有',
  role: '职责',
  goal: '目标',
  mood: '情绪',
  health: '健康',
};

export const STATE_KEYS = Object.keys(STATE_KEY_LABEL);

export const THREAD_KIND_LABEL: Record<string, string> = {
  conflict: '矛盾',
  foreshadow: '伏笔',
  hook: '看点',
};

export const THREAD_KINDS = Object.keys(THREAD_KIND_LABEL);

export const THREAD_STATUS_LABEL: Record<string, string> = {
  open: '进行中',
  advancing: '推进中',
  paid_off: '已收口',
  abandoned: '已放弃',
  delivered: '已交付',
};

export const THREAD_STATUSES = Object.keys(THREAD_STATUS_LABEL);

export const RELATION_KIND_LABEL: Record<string, string> = {
  kinship: '亲缘',
  belonging: '隶属',
  alliance: '同盟',
  hostile: '敌对',
  social: '其他',
};

export const RELATION_KINDS = Object.keys(RELATION_KIND_LABEL);

/** 事实/状态/关系的当前有效性：区间含当前章（无区间约束视为有效）。 */
export function isActiveAt(
  chapters: Chapter[],
  currentChapterId: string | null,
  fromChapterId: string | null,
  toChapterId: string | null,
): boolean {
  if (!currentChapterId) return true;
  const current = chapterNoOf(chapters, currentChapterId);
  if (current == null) return true;
  const from = chapterNoOf(chapters, fromChapterId);
  const to = chapterNoOf(chapters, toChapterId);
  if (from != null && current < from) return false;
  if (to != null && current > to) return false;
  return true;
}

/** 剧情线一行摘要：埋设章 / 到期章 / 最近推进章（章号口径）。 */
export function threadChapterLine(chapters: Chapter[], thread: CodexThread): string {
  const planted = chapterNoOf(chapters, thread.plantedChapterId);
  const due = chapterNoOf(chapters, thread.dueChapterId);
  const lastBeat = chapterNoOf(chapters, thread.lastBeatChapterId);
  return [
    planted != null ? `埋设于第 ${planted} 章` : null,
    due != null ? `到期第 ${due} 章` : '未排期',
    lastBeat != null ? `推进至第 ${lastBeat} 章` : null,
  ]
    .filter(Boolean)
    .join(' · ');
}

export type FactRow = CodexFact;
export type StateRow = CodexState;
export type RelationRow = CodexRelation;
