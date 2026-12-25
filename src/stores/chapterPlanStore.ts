import { create } from 'zustand';
import { api, errorMessage } from '../api/client';
import type {
  CodexChapterPlan,
  CodexChapterPlanInput,
  CodexChapterSummary,
  CodexChapterSummaryInput,
  CodexTimeline,
  CodexTimelineInput,
  CodexVolumePlan,
  CodexVolumePlanInput,
} from '../api/types';

type ChapterPlanState = {
  /** 当前已加载的书；换书由 loadBook 重置。 */
  bookId: string | null;
  volumePlans: CodexVolumePlan[];
  /** 全书时间线（每章一行）。 */
  timeline: CodexTimeline[];
  /** 全书章摘要（按章节顺序，前情页用）。 */
  summaries: CodexChapterSummary[];
  /** 当前章的作战图与章摘要；换章由 loadChapter 拉取。 */
  chapterId: string | null;
  chapterPlan: CodexChapterPlan | null;
  chapterSummary: CodexChapterSummary | null;
  isLoading: boolean;
  error: string | null;
  loadBook: (bookId: string | null) => Promise<void>;
  loadChapter: (chapterId: string | null) => Promise<void>;
  saveVolumePlan: (bookId: string, input: CodexVolumePlanInput) => Promise<CodexVolumePlan>;
  deleteVolumePlan: (id: string) => Promise<void>;
  saveChapterPlan: (
    bookId: string,
    input: CodexChapterPlanInput,
  ) => Promise<CodexChapterPlan>;
  /** 生成作战图：意向可空（只根据账目生成），返回带写前检查 conflicts 的作战图。 */
  generatePlan: (
    bookId: string,
    chapterId: string,
    intent: string | null,
  ) => Promise<CodexChapterPlan>;
  saveSummary: (
    bookId: string,
    input: CodexChapterSummaryInput,
  ) => Promise<CodexChapterSummary>;
  saveTimeline: (bookId: string, input: CodexTimelineInput) => Promise<CodexTimeline>;
};

/** 作战图 store：卷计划、章作战图、章摘要与时间线（删除随章节级联）。 */
export const useChapterPlanStore = create<ChapterPlanState>()((set, get) => {
  const reloadBook = async (bookId: string) => {
    try {
      const [volumePlans, timeline, summaries] = await Promise.all([
        api.codexVolumePlans(bookId),
        api.codexTimeline(bookId),
        api.codexChapterSummaries(bookId),
      ]);
      set({ volumePlans, timeline, summaries, error: null });
    } catch (err) {
      set({ error: errorMessage(err) });
    }
  };

  return {
    bookId: null,
    volumePlans: [],
    timeline: [],
    summaries: [],
    chapterId: null,
    chapterPlan: null,
    chapterSummary: null,
    isLoading: false,
    error: null,

    loadBook: async (bookId) => {
      if (!bookId) {
        set({
          bookId: null,
          volumePlans: [],
          timeline: [],
          summaries: [],
          chapterId: null,
          chapterPlan: null,
          chapterSummary: null,
        });
        return;
      }
      set({ bookId, isLoading: true });
      await reloadBook(bookId);
      set({ isLoading: false });
    },

    loadChapter: async (chapterId) => {
      if (!chapterId) {
        set({ chapterId: null, chapterPlan: null, chapterSummary: null });
        return;
      }
      set({ chapterId });
      try {
        const [chapterPlan, chapterSummary] = await Promise.all([
          api.codexChapterPlan(chapterId),
          api.codexChapterSummary(chapterId),
        ]);
        set({ chapterPlan, chapterSummary, error: null });
      } catch (err) {
        set({ error: errorMessage(err) });
      }
    },

    saveVolumePlan: async (bookId, input) => {
      const plan = await api.saveCodexVolumePlan(bookId, input);
      await reloadBook(bookId);
      return plan;
    },

    deleteVolumePlan: async (id) => {
      await api.deleteCodexVolumePlan(id);
      const { bookId } = get();
      if (bookId) await reloadBook(bookId);
    },

    saveChapterPlan: async (bookId, input) => {
      const plan = await api.saveCodexChapterPlan(bookId, input);
      set({ chapterPlan: plan });
      return plan;
    },

    generatePlan: async (bookId, chapterId, intent) => {
      const plan = await api.generateChapterPlan(bookId, chapterId, intent);
      set({ chapterPlan: plan });
      return plan;
    },

    saveSummary: async (bookId, input) => {
      const summary = await api.saveCodexChapterSummary(bookId, input);
      set({ chapterSummary: summary });
      await reloadBook(bookId);
      return summary;
    },

    saveTimeline: async (bookId, input) => {
      const record = await api.saveCodexTimeline(bookId, input);
      await reloadBook(bookId);
      return record;
    },
  };
});
