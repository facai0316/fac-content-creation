import { create } from 'zustand';

/** 右侧副栏（章节/设定/版本）当前 tab：跨页面可切换（如对话里的「去查看」）。 */
export type SideTab = 'outline' | 'codex' | 'versions';

type UiState = {
  isBookDropOpen: boolean;
  isNewBookOpen: boolean;
  isChapterDialogOpen: boolean;
  isListCollapsed: boolean;
  isChatOpen: boolean;
  sideTab: SideTab;
  toggleBookDrop: () => void;
  closeBookDrop: () => void;
  openNewBook: () => void;
  closeNewBook: () => void;
  openChapterDialog: () => void;
  closeChapterDialog: () => void;
  toggleListCollapse: () => void;
  /** 展开右侧列表（如对话「去查看」需要把收起的栏自动打开）。 */
  openList: () => void;
  toggleChat: () => void;
  setSideTab: (tab: SideTab) => void;
};

/** 壳层浮层/对话框的开关：从轨道、页面任意位置都能触发。 */
export const useUiStore = create<UiState>()((set) => ({
  isBookDropOpen: false,
  isNewBookOpen: false,
  isChapterDialogOpen: false,
  isListCollapsed: true,
  isChatOpen: true,
  sideTab: 'outline',
  toggleBookDrop: () =>
    set((state) => ({ isBookDropOpen: !state.isBookDropOpen })),
  closeBookDrop: () => set({ isBookDropOpen: false }),
  openNewBook: () => set({ isNewBookOpen: true }),
  closeNewBook: () => set({ isNewBookOpen: false }),
  openChapterDialog: () => set({ isChapterDialogOpen: true }),
  closeChapterDialog: () => set({ isChapterDialogOpen: false }),
  toggleListCollapse: () =>
    set((state) => ({ isListCollapsed: !state.isListCollapsed })),
  openList: () => set({ isListCollapsed: false }),
  toggleChat: () => set((state) => ({ isChatOpen: !state.isChatOpen })),
  setSideTab: (tab) => set({ sideTab: tab }),
}));
