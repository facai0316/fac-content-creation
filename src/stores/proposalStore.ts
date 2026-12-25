import { create } from 'zustand';
import { api, errorMessage } from '../api/client';
import type {
  CodexExtractResult,
  CodexInboxGroup,
  CodexProposal,
  CodexProposalPayload,
} from '../api/types';

type ProposalState = {
  /** 当前已加载的书；换书由 loadBook 重置。 */
  bookId: string | null;
  proposals: CodexProposal[];
  /** 变更日志：按章分组的自动入账记录（含 kept，前端按 status 区分）。 */
  inbox: CodexInboxGroup[];
  isLoading: boolean;
  isExtracting: boolean;
  error: string | null;
  loadBook: (bookId: string | null) => Promise<void>;
  /** 提案确认/丢弃；确认后物化进正式表，全量刷新。 */
  decideProposal: (
    bookId: string,
    proposalId: string,
    confirmed: boolean,
    patch?: CodexProposalPayload,
  ) => Promise<void>;
  /** 批量确认/丢弃：逐条调用，全部处理完后刷新一次；返回成功条数，有失败时抛第一个错误。 */
  decideAll: (bookId: string, proposalIds: string[], confirmed: boolean) => Promise<number>;
  /** 定稿抽取（后端读定稿正文）：新增类自动入账，例外三类进待确认。 */
  extract: (bookId: string, chapterId: string) => Promise<CodexExtractResult>;
  /** 「以后不要再提」：记入屏蔽名单并丢弃该提案。 */
  suppressProposal: (bookId: string, proposalId: string) => Promise<void>;
  /** 撤销一条自动入账。 */
  undoLedger: (entryId: string) => Promise<void>;
  /** 整章撤销；返回撤销条数。 */
  undoChapter: (bookId: string, chapterId: string) => Promise<number>;
  /** 整章保留：不再提示，也不撤销。 */
  keepChapter: (bookId: string, chapterId: string) => Promise<number>;
};

/**
 * 提案 store：待确认提案队列 + 变更日志（自动入账记录）。确认/撤销会改动
 * 事实/状态/剧情线等数据，消费方负责一并刷新账本 store。
 */
export const useProposalStore = create<ProposalState>()((set, get) => {
  const reload = async (bookId: string) => {
    try {
      const [proposals, inbox] = await Promise.all([
        api.listCodexProposals(bookId),
        api.codexInbox(bookId),
      ]);
      set({ proposals, inbox, error: null });
    } catch (err) {
      set({ error: errorMessage(err) });
    }
  };

  return {
    bookId: null,
    proposals: [],
    inbox: [],
    isLoading: false,
    isExtracting: false,
    error: null,

    loadBook: async (bookId) => {
      if (!bookId) {
        set({ bookId: null, proposals: [], inbox: [] });
        return;
      }
      set({ bookId, isLoading: true });
      await reload(bookId);
      set({ isLoading: false });
    },

    decideProposal: async (bookId, proposalId, confirmed, patch) => {
      await api.decideCodexProposal(bookId, proposalId, {
        confirmed,
        patch: patch ?? null,
      });
      await reload(bookId);
    },

    decideAll: async (bookId, proposalIds, confirmed) => {
      let count = 0;
      let firstError: unknown = null;
      for (const proposalId of proposalIds) {
        try {
          await api.decideCodexProposal(bookId, proposalId, { confirmed, patch: null });
          count += 1;
        } catch (err) {
          firstError ??= err;
        }
      }
      await reload(bookId);
      if (firstError != null) throw firstError;
      return count;
    },

    extract: async (bookId, chapterId) => {
      set({ isExtracting: true });
      try {
        const result = await api.extractCodex(bookId, chapterId);
        await reload(bookId);
        return result;
      } finally {
        set({ isExtracting: false });
      }
    },

    suppressProposal: async (bookId, proposalId) => {
      await api.suppressCodexProposal(bookId, proposalId);
      await reload(bookId);
    },

    undoLedger: async (entryId) => {
      await api.undoCodexLedger(entryId);
      const { bookId } = get();
      if (bookId) await reload(bookId);
    },

    undoChapter: async (bookId, chapterId) => {
      const count = await api.undoCodexChapter(bookId, chapterId);
      await reload(bookId);
      return count;
    },

    keepChapter: async (bookId, chapterId) => {
      const count = await api.keepCodexChapter(bookId, chapterId);
      await reload(bookId);
      return count;
    },
  };
});
