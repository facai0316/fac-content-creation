import { useState } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Text } from '@astryxdesign/core/Text';
import { Button } from '@astryxdesign/core/Button';
import { Badge } from '@astryxdesign/core/Badge';
import { Icon } from '@astryxdesign/core/Icon';
import { List, ListItem } from '@astryxdesign/core/List';
import {
  SegmentedControl,
  SegmentedControlItem,
} from '@astryxdesign/core/SegmentedControl';
import {
  BookOpenIcon,
  ChatBubbleLeftRightIcon,
  ClockIcon,
  PlusIcon,
} from '@heroicons/react/24/outline';
import type { Book, Chapter } from '../api/types';
import { ChatPanel } from './ChatPanel';

type SideTab = 'outline' | 'chat' | 'codex' | 'versions';

const TABS: { key: SideTab; label: string }[] = [
  { key: 'outline', label: '章节' },
  { key: 'chat', label: '对话' },
  { key: 'codex', label: '设定' },
  { key: 'versions', label: '版本' },
];

function statusBadge(status: string) {
  if (status === 'final') return <Badge label="定稿" variant="success" />;
  if (status === 'revise') return <Badge label="修订" variant="warning" />;
  return null;
}

export function RightPanel({
  book,
  chapters,
  chapter,
  chapterContent,
  selection,
  selectedChapterId,
  onSelectChapter,
  onCreateChapter,
  onInsertText,
}: {
  book: Book | null;
  chapters: Chapter[];
  chapter: Chapter | null;
  chapterContent: string;
  selection: string;
  selectedChapterId: string | null;
  onSelectChapter: (id: string) => void;
  onCreateChapter: () => void;
  onInsertText: (text: string) => void;
}) {
  const [activeTab, setActiveTab] = useState<SideTab>('outline');

  const handleSelectChapter = (id: string) => {
    onSelectChapter(id);
  };

  return (
    <aside className="side" aria-label="章节与助手">
      <Stack paddingInline={3} paddingBlock={2}>
        <SegmentedControl
          size="sm"
          layout="fill"
          value={activeTab}
          onChange={(value) => setActiveTab(value as SideTab)}
          label="助手视图">
          {TABS.map((tab) => (
            <SegmentedControlItem
              key={tab.key}
              value={tab.key}
              label={tab.label}
            />
          ))}
        </SegmentedControl>
      </Stack>

      {book && activeTab === 'chat' ? (
        <ChatPanel
          book={book}
          chapter={chapter}
          chapterContent={chapterContent}
          selection={selection}
          onInsert={onInsertText}
        />
      ) : (
        <Stack className="side-body" direction="vertical">
          {!book ? (
            <Stack className="side-empty" hAlign="center" vAlign="center" gap={2}>
              <Icon icon={BookOpenIcon} size="sm" color="secondary" />
              <Text type="supporting" color="secondary">
                还没有选书。
                <br />
                从 AppBar 底部的「选书」里挑一本，章节会列在这里。
              </Text>
            </Stack>
          ) : activeTab === 'outline' ? (
            <Stack direction="vertical" gap={1}>
              <Stack
                className="side-section-head"
                direction="horizontal"
                hAlign="between"
                vAlign="center">
                <Text type="label" color="secondary">
                  章节 · {chapters.length}
                </Text>
                <Button
                  label="新建章节"
                  size="sm"
                  variant="primary"
                  icon={<Icon icon={PlusIcon} size="xsm" color="inherit" />}
                  onClick={onCreateChapter}
                />
              </Stack>
              {chapters.length === 0 ? (
                <Stack className="side-empty" hAlign="center" vAlign="center" gap={2}>
                  <Icon icon={BookOpenIcon} size="sm" color="secondary" />
                  <Text type="supporting" color="secondary">
                    这本书还没有章节
                  </Text>
                </Stack>
              ) : (
                <List density="compact" edge="outset">
                  {chapters.map((item) => (
                    <ListItem
                      key={item.id}
                      itemKey={item.id}
                      isSelected={item.id === selectedChapterId}
                      startContent={
                        <Icon icon={BookOpenIcon} size="sm" color="secondary" />
                      }
                      label={item.title}
                      endContent={
                        <Stack direction="horizontal" gap={1.5} vAlign="center">
                          {statusBadge(item.status)}
                          <Text type="supporting" color="secondary">
                            {item.wordCount > 0 ? `${item.wordCount} 字` : '空'}
                          </Text>
                        </Stack>
                      }
                      onClick={() => handleSelectChapter(item.id)}
                    />
                  ))}
                </List>
              )}
            </Stack>
          ) : activeTab === 'versions' ? (
            <Stack className="side-empty" hAlign="center" vAlign="center" gap={2}>
              <Icon icon={ClockIcon} size="sm" color="secondary" />
              <Text type="supporting" color="secondary">
                本章还没有历史版本
                <br />
                自动保存只更新当前稿，版本快照在下一版接入
              </Text>
            </Stack>
          ) : activeTab === 'codex' ? (
            <Stack className="side-empty" hAlign="center" vAlign="center" gap={2}>
              <Icon icon={BookOpenIcon} size="sm" color="secondary" />
              <Text type="supporting" color="secondary">
                设定集还没接入
                <br />
                人物、地点与伏笔会在这里跟着书走
              </Text>
            </Stack>
          ) : (
            <Stack className="side-empty" hAlign="center" vAlign="center" gap={2}>
              <Icon icon={ChatBubbleLeftRightIcon} size="sm" color="secondary" />
              <Text type="supporting" color="secondary">
                还没有对话
                <br />
                选中正文后，可以让 Agent 续写或改写；用户消息会用紫色标出
              </Text>
            </Stack>
          )}
        </Stack>
      )}
    </aside>
  );
}
