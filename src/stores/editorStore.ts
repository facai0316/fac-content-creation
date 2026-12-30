import { create } from 'zustand';
import { useWorkspaceStore } from './workspaceStore';
import type { Chapter, ChapterUpdate } from '../api/types';

const AUTOSAVE_DELAY = 2000;

export type SaveState = 'idle' | 'saving' | 'saved' | 'error';

/** 与后端同一口径：去掉空白字符后的字符数。 */
export function countWords(text: string): number {
  let count = 0;
  for (const ch of text) {
    if (!/\s/.test(ch)) count += 1;
  }
  return count;
}

function clockLabel(date: Date): string {
  const hh = String(date.getHours()).padStart(2, '0');
  const mm = String(date.getMinutes()).padStart(2, '0');
  return `${hh}:${mm}`;
}

/** 一次「引用位置到正文」：引用发出后随消息持久化并进入 Agent 上下文。 */
export interface ChapterQuote {
  chapterId: string;
  /** 第几章（orderIndex + 1，与界面展示一致）。 */
  chapterNo: number;
  startLine: number;
  endLine: number;
  text: string;
}

/** 一次草稿引用（ADR 0006）：与正文引用同构，发送后随消息持久化进上下文。 */
export interface DraftQuote {
  draftId: string;
  /** 列表标题口径：content 首行推导，供徽标展示。 */
  title: string;
  text: string;
}

type EditorState = {
  loadedId: string | null;
  content: string;
  dirty: boolean;
  saveState: SaveState;
  savedAt: string | null;
  error: string | null;
  /** 正文中选中的片段，供「润色这段」使用。 */
  selection: string;
  /** 选区在正文中的偏移，供引用时换算行号。 */
  selectionStart: number;
  selectionEnd: number;
  /** 待随下一条消息发送的正文引用；发送后由 chat 栏清除。 */
  quote: ChapterQuote | null;
  /** 待随下一条消息发送的草稿引用（可多条）；与正文引用互斥共存均可，发送后清除。 */
  draftQuotes: DraftQuote[];
  /** 卡片入稿的变更区间（新正文中的字符偏移）：编辑器消费后置空，
      用于滚动定位与短暂淡绿高亮。 */
  pendingFlash: { from: number; to: number } | null;
  timer: number | null;
  /**
   * 跟随选中的章节加载正文；切章前先把旧章 flush，避免丢字。
   * 同一章重复 open（如保存后 chapters 列表刷新）直接跳过，不覆盖输入中的草稿。
   */
  open: (chapter: Chapter | null) => Promise<void>;
  update: (text: string) => void;
  updateSelection: (text: string, start: number, end: number) => void;
  /** 把当前选中片段登记为引用（带章号与行号）；无选中时不动作。 */
  quoteSelection: (chapter: { id: string; orderIndex: number }) => void;
  quoteDraft: (draft: { id: string; title: string; text: string }) => void;
  clearQuote: () => void;
  /** 清除草稿引用：带 id 只移除那一条，不带则全部清除。 */
  clearDraftQuote: (draftId?: string) => void;
  insertText: (text: string) => void;
  replaceText: (anchor: string, text: string) => void;
  /** 替换第 startLine～endLine 行（含，从 1 计）；越界部分钳回正文行数。 */
  replaceLines: (startLine: number, endLine: number, text: string) => void;
  /** 整章替换：以新正文覆盖当前草稿。 */
  replaceContent: (text: string) => void;
  /** 编辑器消费完 pendingFlash 后置空。 */
  clearFlash: () => void;
  flush: () => Promise<void>;
  applyMeta: (input: ChapterUpdate) => Promise<void>;
};

/**
 * 章节正文草稿：输入即改本地，2s 防抖落库；切章/失焦前由调用方 flush。
 */
export const useEditorStore = create<EditorState>()((set, get) => {
  const clearTimer = () => {
    const { timer } = get();
    if (timer !== null) {
      window.clearTimeout(timer);
      set({ timer: null });
    }
  };

  const flush = async () => {
    clearTimer();
    const { loadedId, dirty, content } = get();
    if (!loadedId || !dirty) return;
    set({ dirty: false, saveState: 'saving' });
    try {
      await useWorkspaceStore.getState().updateChapter(loadedId, { content });
      set({ saveState: 'saved', savedAt: clockLabel(new Date()), error: null });
    } catch (err) {
      set({
        dirty: true,
        saveState: 'error',
        error: err instanceof Error ? err.message : '保存失败，请重试',
      });
    }
  };

  return {
    loadedId: null,
    content: '',
    dirty: false,
    saveState: 'idle',
    savedAt: null,
    error: null,
    selection: '',
    selectionStart: 0,
    selectionEnd: 0,
    quote: null,
    draftQuotes: [],
    pendingFlash: null,
    timer: null,

    open: async (chapter) => {
      if (!chapter) {
        await flush();
        clearTimer();
        set({
          loadedId: null,
          content: '',
          dirty: false,
          saveState: 'idle',
          savedAt: null,
          error: null,
          selection: '',
          selectionStart: 0,
          selectionEnd: 0,
          quote: null,
          draftQuotes: [],
          pendingFlash: null,
        });
        return;
      }
      if (chapter.id === get().loadedId) return;
      await flush();
      set({
        loadedId: chapter.id,
        content: chapter.content,
        dirty: false,
        saveState: 'idle',
        savedAt: null,
        error: null,
        selection: '',
        selectionStart: 0,
        selectionEnd: 0,
        quote: null,
        draftQuotes: [],
        pendingFlash: null,
      });
    },

    update: (next) => {
      set({ content: next, dirty: true, saveState: 'saving' });
      clearTimer();
      set({
        timer: window.setTimeout(() => {
          set({ timer: null });
          void flush();
        }, AUTOSAVE_DELAY),
      });
    },

    updateSelection: (text, start, end) =>
      set({ selection: text, selectionStart: start, selectionEnd: end }),

    quoteSelection: (chapter) => {
      const { selection, selectionStart, selectionEnd, content } = get();
      const text = selection.trim();
      if (!text) return;
      // 行号按正文换行计：第 N 行 = 前 offset 个字符里的第 N 段。
      const lineAt = (offset: number) => content.slice(0, offset).split('\n').length;
      // 选区末尾恰好停在换行符上时，该符属于上一行的收尾，行号回退一行。
      const endsAtNewline = content.slice(selectionEnd - 1, selectionEnd) === '\n';
      set({
        quote: {
          chapterId: chapter.id,
          chapterNo: chapter.orderIndex + 1,
          startLine: lineAt(selectionStart),
          endLine: lineAt(selectionEnd) - (endsAtNewline ? 1 : 0),
          text,
        },
      });
    },

    clearQuote: () => set({ quote: null }),

    /** 把草稿登记为引用（快照全文与标题），可叠加多条；同一草稿重复引用时
        以最新快照原位更新，无有效内容时不动作。 */
    quoteDraft: (draft) => {
      const text = draft.text.trim();
      if (!text) return;
      const rest = get().draftQuotes.filter((item) => item.draftId !== draft.id);
      set({
        draftQuotes: [...rest, { draftId: draft.id, title: draft.title, text }],
      });
    },

    clearDraftQuote: (draftId) =>
      set({
        draftQuotes: draftId
          ? get().draftQuotes.filter((item) => item.draftId !== draftId)
          : [],
      }),

    /** 把生成结果接到正文末尾；是否采纳由用户点「插入正文」决定。
        同时登记变更区间，供编辑器滚动定位与短暂高亮。 */
    insertText: (text) => {
      const addition = text.trim();
      if (!addition) return;
      const current = get().content;
      const separator =
        current.trim().length === 0 ? '' : current.endsWith('\n') ? '\n' : '\n\n';
      const from = (current + separator).length;
      set({ pendingFlash: { from, to: from + addition.length } });
      get().update(`${current}${separator}${addition}`);
    },

    /** 用改写结果替换锚点片段；锚点在正文里找不到时退化为追加到末尾。 */
    replaceText: (anchor, text) => {
      const replacement = text.trim();
      if (!replacement) return;
      const current = get().content;
      const target = anchor.trim();
      const start = target ? current.indexOf(target) : -1;
      if (start < 0) {
        get().insertText(replacement);
        return;
      }
      set({ pendingFlash: { from: start, to: start + replacement.length } });
      get().update(
        current.slice(0, start) + replacement + current.slice(start + target.length),
      );
    },

    /** 用改写结果替换行区间：行号口径与引用块/grep 一致（按 \n 拆行、从 1 计）。
        行号是生成时刻的快照，作者若已编辑过正文，越界部分钳回现有行数。 */
    replaceLines: (startLine, endLine, text) => {
      const replacement = text.trim();
      if (!replacement) return;
      const lines = get().content.split('\n');
      const start = Math.max(0, Math.min(startLine, lines.length) - 1);
      const end = Math.max(start, Math.min(endLine, lines.length) - 1);
      // 变更区间起点 = 前置行拼回正文的长度（首行前没有换行符）。
      const from =
        start === 0 ? 0 : lines.slice(0, start).join('\n').length + 1;
      set({ pendingFlash: { from, to: from + replacement.length } });
      get().update(
        [...lines.slice(0, start), replacement, ...lines.slice(end + 1)].join('\n'),
      );
    },

    /** 整章替换：直接以新正文覆盖草稿，整篇短暂高亮。 */
    replaceContent: (text) => {
      const next = text.trim();
      if (!next) return;
      set({ pendingFlash: { from: 0, to: next.length } });
      get().update(next);
    },

    clearFlash: () => set({ pendingFlash: null }),

    flush,

    applyMeta: async (input) => {
      const { loadedId } = get();
      if (!loadedId) return;
      await flush();
      try {
        await useWorkspaceStore.getState().updateChapter(loadedId, input);
        set({ error: null });
      } catch (err) {
        set({
          saveState: 'error',
          error: err instanceof Error ? err.message : '保存失败，请重试',
        });
        throw err;
      }
    },
  };
});
