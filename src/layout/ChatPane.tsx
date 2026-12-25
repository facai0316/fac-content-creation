import { Stack } from '@astryxdesign/core/Layout';
import { Text } from '@astryxdesign/core/Text';
import { ResizeHandle, useResizable } from '@astryxdesign/core/Resizable';
import type { CSSProperties } from 'react';
import {
  selectSelectedBook,
  selectSelectedChapter,
  useWorkspaceStore,
} from '../stores/workspaceStore';
import { useUiStore } from '../stores/uiStore';
import { ChatPanel } from '../components/ChatPanel';

/**
 * 右侧对话栏：bot 按钮开合（与 wb-side 同款滑合动画），
 * 左缘拖拽把手可调宽度；宽度偏好持久化。
 */
export function ChatPane() {
  const isOpen = useUiStore((state) => state.isChatOpen);
  const book = useWorkspaceStore(selectSelectedBook);
  const chapter = useWorkspaceStore(selectSelectedChapter);

  const chat = useResizable({
    defaultSize: 480,
    minSize: 480,
    // 百分比基准为视口（未传 containerRef），即 60vw；随窗口尺寸重解析。
    maxSize: '60%',
    autoSaveId: 'studio.chat',
    direction: 'horizontal',
  });

  return (
    <>
      {isOpen ? (
        <ResizeHandle
          direction="horizontal"
          isReversed
          hasDivider
          resizable={chat}
          label="调整对话栏宽度"
          pillPlacement="center"
          className="chat-side-handle"
        />
      ) : null}
      <Stack
        className={`chat-side${isOpen ? '' : ' is-collapsed'}`}
        direction="vertical"
        style={
          {
            flexBasis: isOpen ? chat.size : 0,
            // 栏宽注入 CSS 变量：WKWebView 下 flex/固有宽度约束不可靠，
            // 过程条与回复气泡需要用栏宽 px 做定宽（见 app.css）。
            // 剪掉 100px 补偿栏内边距等开销，先按经验值取。
            '--chat-w': `calc(${typeof chat.size === 'number' ? `${chat.size}px` : chat.size} - 100px)`,
          } as CSSProperties
        }
        aria-hidden={!isOpen}>
        {book ? (
          <ChatPanel book={book} chapter={chapter} />
        ) : (
          <Stack className="chat-side-empty" hAlign="center" vAlign="center">
            <Text type="supporting" color="secondary">
              先选一本书，再和 Agent 对话。
            </Text>
          </Stack>
        )}
      </Stack>
    </>
  );
}
