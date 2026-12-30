import { useEffect, useState } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Card } from '@astryxdesign/core/Card';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { Icon } from '@astryxdesign/core/Icon';
import {
  SegmentedControl,
  SegmentedControlItem,
} from '@astryxdesign/core/SegmentedControl';
import { BookOpenIcon, PlusIcon } from '@heroicons/react/24/outline';
import { selectSelectedBook, useWorkspaceStore } from '../stores/workspaceStore';
import { useUiStore } from '../stores/uiStore';
import { useCodexStore } from '../stores/codexStore';
import { useChapterPlanStore } from '../stores/chapterPlanStore';
import { HeaderDivider } from '../components/HeaderDivider';
import { EntityTab } from '../components/codex/EntityTab';
import { ThreadsTab } from '../components/codex/ThreadsTab';
import { TimelineTab } from '../components/codex/TimelineTab';
import { RecapTab } from '../components/codex/RecapTab';
import { StyleTab } from '../components/codex/StyleTab';

/** 按 ADR 0005 的五块分页签。 */
type CodexTab = 'entities' | 'threads' | 'timeline' | 'recap' | 'style';

/** 设定集页：人物与实体 / 剧情线 / 时间线 / 前情 / 文风。 */
export function CodexPage() {
  const book = useWorkspaceStore(selectSelectedBook);
  const isLoading = useCodexStore((state) => state.isLoading);
  const error = useCodexStore((state) => state.error);
  const loadBook = useCodexStore((state) => state.loadBook);
  const loadPlanBook = useChapterPlanStore((state) => state.loadBook);
  const requestCodexAdd = useUiStore((state) => state.requestCodexAdd);
  const [tab, setTab] = useState<CodexTab>('entities');

  const currentBookId = book?.id ?? null;
  useEffect(() => {
    void loadBook(currentBookId);
    // 时间线/前情页签的数据在 chapterPlanStore，本页加载时不依赖工作台右栏。
    void loadPlanBook(currentBookId);
  }, [currentBookId, loadBook, loadPlanBook]);

  if (!book) {
    return (
      <Stack className="page-root codex-page" direction="horizontal">
        <Card className="stage-card" padding={0} elevation="low">
          <Stack className="stage-body" hAlign="center" vAlign="center">
            <Stack className="empty-card" direction="vertical" gap={2} hAlign="center">
              <Icon icon={BookOpenIcon} size="md" color="secondary" />
              <h3>还没有选中的书</h3>
              <Text type="supporting" color="secondary">
                从顶栏「选书」里挑一本，设定集会跟着书走。
              </Text>
            </Stack>
          </Stack>
        </Card>
      </Stack>
    );
  }

  return (
    <Stack className="page-root codex-page" direction="horizontal">
      <Card className="stage-card" padding={0} elevation="low">
        <Stack className="codex-main" direction="vertical">
          <Stack className="ws-header" direction="horizontal" gap={1.5} vAlign="center">
            <Text type="supporting" color="secondary">
              《{book.title}》
            </Text>
            <Text type="supporting" color="secondary">
              丨
            </Text>
            {isLoading ? (
              <Text type="supporting" color="secondary">
                加载中…
              </Text>
            ) : null}
            {error ? (
              <Text type="supporting" color="secondary">
                {error}
              </Text>
            ) : null}
            <Stack className="spacer" />
            {/* 「新建」入口收拢到页头：单个图标按钮，类型在打开的表单里选；
                与页签选择之间用竖线分隔。其他页签没有新建动作，不显示。 */}
            {tab === 'entities' ? (
              <>
                <Button
                  label="新建实体"
                  isIconOnly
                  size="sm"
                  variant="ghost"
                  tooltip="新建实体"
                  icon={<Icon icon={PlusIcon} size="xsm" color="inherit" />}
                  onClick={() => requestCodexAdd({ target: 'entity' })}
                />
                <HeaderDivider />
              </>
            ) : null}
            {tab === 'threads' ? (
              <>
                <Button
                  label="新增剧情线"
                  isIconOnly
                  size="sm"
                  variant="ghost"
                  tooltip="新增剧情线"
                  icon={<Icon icon={PlusIcon} size="xsm" color="inherit" />}
                  onClick={() => requestCodexAdd({ target: 'thread' })}
                />
                <HeaderDivider />
              </>
            ) : null}
            <SegmentedControl
              size="sm"
              value={tab}
              onChange={(value) => setTab(value as CodexTab)}
              label="设定集页签">
              <SegmentedControlItem value="entities" label="人物与实体" />
              <SegmentedControlItem value="threads" label="剧情线" />
              <SegmentedControlItem value="timeline" label="时间线" />
              <SegmentedControlItem value="recap" label="前情" />
              <SegmentedControlItem value="style" label="文风" />
            </SegmentedControl>
          </Stack>

          <Stack
            className={`codex-detail codex-detail--flat${
              tab === 'entities' ? ' codex-detail--flush' : ''
            }`}
            direction="vertical">
            {tab === 'entities' ? <EntityTab /> : null}
            {tab === 'threads' ? <ThreadsTab /> : null}
            {tab === 'timeline' ? <TimelineTab /> : null}
            {tab === 'recap' ? <RecapTab /> : null}
            {tab === 'style' ? <StyleTab /> : null}
          </Stack>
        </Stack>
      </Card>
    </Stack>
  );
}
