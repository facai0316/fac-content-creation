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

type EditorState = {
  loadedId: string | null;
  content: string;
  dirty: boolean;
  saveState: SaveState;
  savedAt: string | null;
  error: string | null;
  /** 正文中选中的片段，供「润色这段」使用。 */
  selection: string;
  timer: number | null;
  /**
   * 跟随选中的章节加载正文；切章前先把旧章 flush，避免丢字。
   * 同一章重复 open（如保存后 chapters 列表刷新）直接跳过，不覆盖输入中的草稿。
   */
  open: (chapter: Chapter | null) => Promise<void>;
  update: (text: string) => void;
  updateSelection: (text: string) => void;
  insertText: (text: string) => void;
  replaceText: (anchor: string, text: string) => void;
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

    updateSelection: (text) => set({ selection: text }),

    /** 把生成结果接到正文末尾；是否采纳由用户点「插入正文」决定。 */
    insertText: (text) => {
      const addition = text.trim();
      if (!addition) return;
      const current = get().content;
      const separator =
        current.trim().length === 0 ? '' : current.endsWith('\n') ? '\n' : '\n\n';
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
      get().update(
        current.slice(0, start) + replacement + current.slice(start + target.length),
      );
    },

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
