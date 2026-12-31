import { create } from 'zustand';
import { api } from '../api/client';

/** 右侧副栏（章节/设定/提案）当前 tab：跨页面可切换（如对话里的「去查看」）。 */
export type SideTab = 'outline' | 'codex' | 'proposals';

/** 外观模式：写入 <Theme mode>，root Theme 会同步 data-theme 到 <html>。 */
export type ThemeMode = 'light' | 'dark';

/** 「和 Agent 讨论」的跨组件请求：草稿页发起，ChatPanel 消费后清空（ADR 0006）。 */
export interface DraftDiscussRequest {
  draftId: string;
  title: string;
  text: string;
}

/** 设定集「新建」按钮的跨组件信号：页头发起，EntityTab/ThreadsTab 消费后清空。 */
export interface CodexAddSignal {
  target: 'entity' | 'thread';
}

const THEME_MODE_KEY = 'studio-theme-mode';

type UiState = {
  isBookDropOpen: boolean;
  isNewBookOpen: boolean;
  /** 正在编辑/待删除的书籍 id；null 表示对话框关闭。 */
  editingBookId: string | null;
  deletingBookId: string | null;
  isChapterDialogOpen: boolean;
  isListCollapsed: boolean;
  isChatOpen: boolean;
  sideTab: SideTab;
  themeMode: ThemeMode;
  /** 待发送的草稿讨论请求；ChatPanel 消费（发送或提示冲突）后置回 null。 */
  draftDiscussRequest: DraftDiscussRequest | null;
  requestDraftDiscuss: (request: DraftDiscussRequest) => void;
  clearDraftDiscuss: () => void;
  /** 待处理的设定集「新建」请求；对应页签消费后置回 null。 */
  codexAddSignal: CodexAddSignal | null;
  /** 后台任务抽屉（导航轨底部的消息图标点开）。 */
  isTaskDrawerOpen: boolean;
  toggleTaskDrawer: () => void;
  closeTaskDrawer: () => void;
  requestCodexAdd: (signal: CodexAddSignal) => void;
  consumeCodexAdd: () => void;
  toggleBookDrop: () => void;
  closeBookDrop: () => void;
  openNewBook: () => void;
  closeNewBook: () => void;
  openEditBook: (id: string) => void;
  closeEditBook: () => void;
  openDeleteBook: (id: string) => void;
  closeDeleteBook: () => void;
  openChapterDialog: () => void;
  closeChapterDialog: () => void;
  toggleListCollapse: () => void;
  /** 展开右侧列表（如对话「去查看」需要把收起的栏自动打开）。 */
  openList: () => void;
  toggleChat: () => void;
  setSideTab: (tab: SideTab) => void;
  /** 启动后异步恢复持久化的主题偏好（app_settings）；无存档跟随系统偏好。 */
  initTheme: () => Promise<void>;
  toggleThemeMode: () => void;
};

/** 壳层浮层/对话框的开关：从轨道、页面任意位置都能触发。 */
export const useUiStore = create<UiState>()((set) => ({
  isBookDropOpen: false,
  isNewBookOpen: false,
  editingBookId: null,
  deletingBookId: null,
  isChapterDialogOpen: false,
  isListCollapsed: true,
  isChatOpen: true,
  sideTab: 'outline',
  themeMode: window.matchMedia('(prefers-color-scheme: dark)').matches
    ? 'dark'
    : 'light',
  draftDiscussRequest: null,
  requestDraftDiscuss: (request) => set({ draftDiscussRequest: request }),
  clearDraftDiscuss: () => set({ draftDiscussRequest: null }),
  codexAddSignal: null,
  requestCodexAdd: (signal) => set({ codexAddSignal: signal }),
  consumeCodexAdd: () => set({ codexAddSignal: null }),
  isTaskDrawerOpen: false,
  toggleTaskDrawer: () => set((state) => ({ isTaskDrawerOpen: !state.isTaskDrawerOpen })),
  closeTaskDrawer: () => set({ isTaskDrawerOpen: false }),
  toggleBookDrop: () =>
    set((state) => ({ isBookDropOpen: !state.isBookDropOpen })),
  closeBookDrop: () => set({ isBookDropOpen: false }),
  openNewBook: () => set({ isNewBookOpen: true }),
  closeNewBook: () => set({ isNewBookOpen: false }),
  openEditBook: (id) => set({ editingBookId: id }),
  closeEditBook: () => set({ editingBookId: null }),
  openDeleteBook: (id) => set({ deletingBookId: id }),
  closeDeleteBook: () => set({ deletingBookId: null }),
  openChapterDialog: () => set({ isChapterDialogOpen: true }),
  closeChapterDialog: () => set({ isChapterDialogOpen: false }),
  toggleListCollapse: () =>
    set((state) => ({ isListCollapsed: !state.isListCollapsed })),
  openList: () => set({ isListCollapsed: false }),
  toggleChat: () => set((state) => ({ isChatOpen: !state.isChatOpen })),
  setSideTab: (tab) => set({ sideTab: tab }),
  initTheme: async () => {
    const saved = await api.getSetting(THEME_MODE_KEY);
    if (saved === 'light' || saved === 'dark') set({ themeMode: saved });
  },
  toggleThemeMode: () =>
    set((state) => {
      const themeMode: ThemeMode =
        state.themeMode === 'dark' ? 'light' : 'dark';
      void api.setSetting(THEME_MODE_KEY, themeMode);
      return { themeMode };
    }),
}));
