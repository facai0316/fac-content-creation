import { Stack } from '@astryxdesign/core/Layout';
import { ResizeHandle, useResizable } from '@astryxdesign/core/Resizable';
import { RightPanel } from '../components/RightPanel';

/**
 * 工作台右侧副栏：主面板右上角按钮折叠（滑合动画）；
 * 左缘拖拽把手可调宽度，默认 40% 视口宽，宽度偏好持久化。
 */
export function ListPane({ isCollapsed }: { isCollapsed: boolean }) {
  const side = useResizable({
    defaultSize: '40%',
    minSize: 272,
    maxSize: '60%',
    autoSaveId: 'studio.side',
    direction: 'horizontal',
  });

  return (
    <>
      {!isCollapsed ? (
        <ResizeHandle
          direction="horizontal"
          isReversed
          hasDivider
          resizable={side}
          label="调整侧栏宽度"
          pillPlacement="center"
          className="wb-side-handle"
        />
      ) : null}
      <Stack
        className={`wb-side${isCollapsed ? ' is-collapsed' : ''}`}
        direction="vertical"
        style={{ flexBasis: isCollapsed ? 0 : side.size }}
        aria-hidden={isCollapsed}>
        <RightPanel />
      </Stack>
    </>
  );
}
