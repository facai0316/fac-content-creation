import { useEffect, useState } from 'react';
import { useNavigate } from 'react-router';
import { Stack } from '@astryxdesign/core/Layout';
import { Card } from '@astryxdesign/core/Card';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { Icon } from '@astryxdesign/core/Icon';
import {
  SegmentedControl,
  SegmentedControlItem,
} from '@astryxdesign/core/SegmentedControl';
import { BookOpenIcon } from '@heroicons/react/24/outline';
import { selectSelectedBook, useWorkspaceStore } from '../stores/workspaceStore';
import { useCodexStore } from '../stores/codexStore';
import { EntityTab } from '../components/codex/EntityTab';
import { ThreadsTab } from '../components/codex/ThreadsTab';
import { TimelineTab } from '../components/codex/TimelineTab';
import { RecapTab } from '../components/codex/RecapTab';

/** 按 ADR 0005 的五块分页签。 */
type CodexTab = 'entities' | 'threads' | 'timeline' | 'recap' | 'style';

/** 设定集页：人物与实体 / 剧情线 / 时间线 / 前情 / 文风。 */
export function CodexPage() {
  const book = useWorkspaceStore(selectSelectedBook);
  const isLoading = useCodexStore((state) => state.isLoading);
  const error = useCodexStore((state) => state.error);
  const loadBook = useCodexStore((state) => state.loadBook);
  const navigate = useNavigate();
  const [tab, setTab] = useState<CodexTab>('entities');

  const currentBookId = book?.id ?? null;
  useEffect(() => {
    void loadBook(currentBookId);
  }, [currentBookId, loadBook]);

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

          <Stack className="codex-detail codex-detail--flat" direction="vertical">
            {tab === 'entities' ? <EntityTab /> : null}
            {tab === 'threads' ? <ThreadsTab /> : null}
            {tab === 'timeline' ? <TimelineTab /> : null}
            {tab === 'recap' ? <RecapTab /> : null}
            {tab === 'style' ? (
              <Stack className="codex-card ledger-row" direction="vertical" gap={1}>
                <Text type="body" weight="medium">
                  文风档案与样章
                </Text>
                <Text type="supporting" color="secondary">
                  禁用词、必须保持的写法、人物口吻与样章在文风页维护；启用样章后自动注入续写提示。
                </Text>
                <Stack direction="horizontal" hAlign="end">
                  <Button
                    label="打开文风页"
                    size="sm"
                    variant="primary"
                    onClick={() => navigate('/style')}
                  />
                </Stack>
              </Stack>
            ) : null}
          </Stack>
        </Stack>
      </Card>
    </Stack>
  );
}
