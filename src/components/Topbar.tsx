import { Stack } from '@astryxdesign/core/Layout';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';

export function Topbar({
  pageLabel,
  bookTitle,
  hasBook,
  hasChapter,
  onCreateChapter,
  onOpenChapterMenu,
}: {
  pageLabel: string;
  bookTitle: string | null;
  hasBook: boolean;
  hasChapter: boolean;
  onCreateChapter: () => void;
  onOpenChapterMenu: () => void;
}) {
  return (
    <header className="topbar">
      <Stack direction="horizontal" gap={2} vAlign="center">
        <Text type="label">{pageLabel}</Text>
        <Text type="supporting" color="secondary">
          ·
        </Text>
        <Text type="supporting" color="secondary">
          {bookTitle ?? '未选书'}
        </Text>
      </Stack>
      {hasBook ? (
        <Stack className="topbar-actions" direction="horizontal" gap={1.5}>
          <Button
            label="新建章节"
            size="sm"
            variant="primary"
            onClick={onCreateChapter}
          />
          {hasChapter ? (
            <Button
              label="本章 ⋯"
              size="sm"
              variant="ghost"
              onClick={onOpenChapterMenu}
            />
          ) : null}
        </Stack>
      ) : null}
    </header>
  );
}
