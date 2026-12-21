import { useState } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Text } from '@astryxdesign/core/Text';
import { Button } from '@astryxdesign/core/Button';
import { Badge } from '@astryxdesign/core/Badge';
import { Icon } from '@astryxdesign/core/Icon';
import {
  BookOpenIcon,
  ChatBubbleLeftRightIcon,
  ClockIcon,
  PlusIcon,
} from '@heroicons/react/24/outline';
import type { Book, Chapter } from '../api/types';
import { ChatPanel } from './ChatPanel';

type SideTab = 'chat' | 'outline' | 'codex' | 'versions';

const TABS: { key: SideTab; label: string }[] = [
  { key: 'chat', label: '对话' },
  { key: 'outline', label: '大纲' },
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
  const [activeTab, setActiveTab] = useState<SideTab>('chat');

  const handleSelectChapter = (id: string) => {
    onSelectChapter(id);
    setActiveTab('chat');
  };

  return (
    <aside className="side" aria-label="助手面板">
      <Stack className="side-tabs" direction="horizontal" gap={0.5}>
        {TABS.map((tab) => (
          <button
            key={tab.key}
            type="button"
            className={`side-tab${activeTab === tab.key ? ' is-current' : ''}`}
            aria-current={activeTab === tab.key ? 'true' : undefined}
            onClick={() => setActiveTab(tab.key)}>
            {tab.label}
          </button>
        ))}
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
              <Icon icon={ChatBubbleLeftRightIcon} size="sm" color="secondary" />
              <Text type="supporting" color="secondary">
                还没有选书。
                <br />
                选中后，对话、大纲、设定、版本都跟着这本书走。
              </Text>
            </Stack>
          ) : activeTab === 'outline' ? (
          <Stack direction="vertical" gap={1}>
            <Stack className="side-section-head" direction="horizontal" hAlign="between" vAlign="center">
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
              chapters.map((chapter) => (
                <button
                  key={chapter.id}
                  type="button"
                  className={`chapter-row${chapter.id === selectedChapterId ? ' is-current' : ''}`}
                  onClick={() => handleSelectChapter(chapter.id)}>
                  <Stack className="no">
                    <Text type="supporting">{chapter.orderIndex + 1}</Text>
                  </Stack>
                  <Stack className="title">
                    <Text type="body">{chapter.title}</Text>
                  </Stack>
                  {statusBadge(chapter.status) ?? (
                    <Stack className="tail">
                      <Text type="supporting" color="secondary">
                        {chapter.wordCount > 0 ? `${chapter.wordCount} 字` : '空'}
                      </Text>
                    </Stack>
                  )}
                </button>
              ))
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
