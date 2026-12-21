import { Stack } from '@astryxdesign/core/Layout';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { Icon } from '@astryxdesign/core/Icon';
import { Badge } from '@astryxdesign/core/Badge';
import { BookOpenIcon } from '@heroicons/react/24/outline';
import type { Book, Chapter } from '../api/types';
import type { SaveState } from '../hooks/useChapterEditor';

function formatSavedAt(iso: string | null): string {
  if (!iso) return '已保存';
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return '已保存';
  return `已保存 ${String(date.getHours()).padStart(2, '0')}:${String(
    date.getMinutes(),
  ).padStart(2, '0')}`;
}

function statusBadge(status: string) {
  if (status === 'final') return <Badge label="定稿" variant="success" />;
  if (status === 'revise') return <Badge label="修订" variant="warning" />;
  return <Badge label="草稿" variant="neutral" />;
}

export function WorkbenchPage({
  book,
  chapter,
  editor,
  onPickBook,
  onNewBook,
  onCreateChapter,
}: {
  book: Book | null;
  chapter: Chapter | null;
  editor: {
    content: string;
    wordCount: number;
    saveState: SaveState;
    savedAt: string | null;
    update: (next: string) => void;
    updateSelection: (text: string) => void;
    flush: () => Promise<void>;
  };
  onPickBook: () => void;
  onNewBook: () => void;
  onCreateChapter: () => void;
}) {
  if (!book) {
    return (
      <Stack className="empty-frame" hAlign="center" vAlign="center">
        <Stack className="empty-card" direction="vertical" gap={0}>
          <Stack className="empty-icon" hAlign="center" vAlign="center">
            <Icon icon={BookOpenIcon} size="md" color="secondary" />
          </Stack>
          <h3>还没有选中的书</h3>
          <p>从左侧「选书」里挑一本接着写，或者直接新建一本。</p>
          <Stack className="empty-actions" direction="horizontal" gap={2} hAlign="center">
            <Button label="选一本书" onClick={onPickBook} />
            <Button label="新建一本书" variant="primary" onClick={onNewBook} />
          </Stack>
          <Stack className="empty-hint">
            <Text type="supporting" color="secondary">
              选中后，这里会变成正文编辑器；右侧是对话、大纲、设定、版本。
            </Text>
          </Stack>
        </Stack>
      </Stack>
    );
  }

  if (!chapter) {
    return (
      <Stack className="empty-frame" hAlign="center" vAlign="center">
        <Stack className="empty-card" direction="vertical" gap={0}>
          <Stack className="empty-icon" hAlign="center" vAlign="center">
            <Icon icon={BookOpenIcon} size="md" color="secondary" />
          </Stack>
          <h3>这本书还没有章节</h3>
          <p>新建第一章，就可以开始写正文了。</p>
          <Stack
            className="empty-actions"
            direction="horizontal"
            gap={2}
            hAlign="center">
            <Button
              label="新建第一章"
              variant="primary"
              onClick={onCreateChapter}
            />
          </Stack>
        </Stack>
      </Stack>
    );
  }

  const saveLabel =
    editor.saveState === 'saving'
      ? '保存中…'
      : editor.saveState === 'error'
        ? '保存失败'
        : editor.savedAt
          ? `已保存 ${editor.savedAt}`
          : formatSavedAt(chapter.updatedAt);

  const syncSelection = (element: HTMLTextAreaElement) => {
    editor.updateSelection(
      element.value.slice(element.selectionStart, element.selectionEnd),
    );
  };

  return (
    <Stack className="ws" direction="vertical">
      <Stack className="ws-scroll">
        <Stack className="ws-inner" direction="vertical">
          <Stack className="ws-meta" direction="horizontal" gap={1.5}>
            <Text type="supporting" color="secondary">
              {book.title}
            </Text>
            <Text type="supporting" color="secondary">
              /
            </Text>
            <Text type="supporting" color="secondary">
              第 {chapter.orderIndex + 1} 章 {chapter.title}
            </Text>
            <Stack className="spacer" />
            <Text type="supporting" color="secondary">
              {saveLabel}
            </Text>
            <Text type="supporting" color="secondary">
              {editor.wordCount} 字
            </Text>
          </Stack>

          <h2 className="ws-title">第 {chapter.orderIndex + 1} 章</h2>

          <Stack className="ws-sub" direction="horizontal" gap={2} vAlign="center">
            {statusBadge(chapter.status)}
            <Text type="supporting" color="secondary">
              自动保存已开启 · 输入后 0.8 秒落库
            </Text>
          </Stack>

          <textarea
            className="prose-input"
            aria-label="章节正文"
            value={editor.content}
            placeholder="从第一句开始写。也可以先跟右边说你想写什么。"
            onChange={(event) => editor.update(event.target.value)}
            onSelect={(event) => syncSelection(event.currentTarget)}
            onKeyUp={(event) => syncSelection(event.currentTarget)}
            onMouseUp={(event) => syncSelection(event.currentTarget)}
            onBlur={() => void editor.flush()}
          />
        </Stack>
      </Stack>
    </Stack>
  );
}
