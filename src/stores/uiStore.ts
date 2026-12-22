import { create } from 'zustand';

type UiState = {
  isBookDropOpen: boolean;
  isNewBookOpen: boolean;
  isChapterDialogOpen: boolean;
  isListCollapsed: boolean;
  isChatOpen: boolean;
  toggleBookDrop: () => void;
  closeBookDrop: () => void;
  openNewBook: () => void;
  closeNewBook: () => void;
  openChapterDialog: () => void;
  closeChapterDialog: () => void;
  toggleListCollapse: () => void;
  toggleChat: () => void;
};

/** 壳层浮层/对话框的开关：从轨道、页面任意位置都能触发。 */
export const useUiStore = create<UiState>()((set) => ({
  isBookDropOpen: false,
  isNewBookOpen: false,
  isChapterDialogOpen: false,
  isListCollapsed: false,
  isChatOpen: false,
  toggleBookDrop: () =>
    set((state) => ({ isBookDropOpen: !state.isBookDropOpen })),
  closeBookDrop: () => set({ isBookDropOpen: false }),
  openNewBook: () => set({ isNewBookOpen: true }),
  closeNewBook: () => set({ isNewBookOpen: false }),
  openChapterDialog: () => set({ isChapterDialogOpen: true }),
  closeChapterDialog: () => set({ isChapterDialogOpen: false }),
  toggleListCollapse: () =>
    set((state) => ({ isListCollapsed: !state.isListCollapsed })),
  toggleChat: () => set((state) => ({ isChatOpen: !state.isChatOpen })),
}));
