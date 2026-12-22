import { Stack } from '@astryxdesign/core/Layout';
import { RightPanel } from '../components/RightPanel';

/** 工作台右侧章节列表：仅由主面板右上角的按钮折叠，宽度滑动动画。 */
export function ListPane({ isCollapsed }: { isCollapsed: boolean }) {
  return (
    <Stack
      className={`wb-side${isCollapsed ? ' is-collapsed' : ''}`}
      direction="vertical"
      aria-hidden={isCollapsed}>
      <RightPanel />
    </Stack>
  );
}
