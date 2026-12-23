import { useEffect } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Text } from '@astryxdesign/core/Text';
import { Icon } from '@astryxdesign/core/Icon';
import { List, ListItem } from '@astryxdesign/core/List';
import { BookOpenIcon } from '@heroicons/react/24/outline';
import {
  selectSelectedBook,
  selectSelectedChapter,
  useWorkspaceStore,
} from '../stores/workspaceStore';
import { useEditorStore } from '../stores/editorStore';
import { useCodexStore } from '../stores/codexStore';
import { CATEGORY_LABEL } from './codexLabels';

/** 右栏「设定」tab：本章注入预览（AI 现在知道的设定）。 */
export function CodexSidePanel() {
  const book = useWorkspaceStore(selectSelectedBook);
  const chapter = useWorkspaceStore(selectSelectedChapter);
  const content = useEditorStore((state) => state.content);
  const loadBook = useCodexStore((state) => state.loadBook);
  const loadPreview = useCodexStore((state) => state.loadPreview);
  const preview = useCodexStore((state) => state.preview);

  // 换书/打开 tab 时加载设定数据。
  useEffect(() => {
    void loadBook(book?.id ?? null);
  }, [book?.id, loadBook]);

  // 换章时刷新注入预览（正文尾部取当前草稿的末段）。
  useEffect(() => {
    if (!book || !chapter) return;
    const tail = `${chapter.title}\n${content.slice(-2000)}`;
    void loadPreview(chapter.id, tail);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [book?.id, chapter?.id, loadPreview]);

  if (!book || !chapter) {
    return (
      <Stack className="side-empty" hAlign="center" vAlign="center" gap={2}>
        <Icon icon={BookOpenIcon} size="sm" color="secondary" />
        <Text type="supporting" color="secondary">
          选一本书并打开章节后，这里会显示本章注入的设定。
        </Text>
      </Stack>
    );
  }

  const bundles = preview?.bundles ?? [];

  return (
    <Stack direction="vertical" gap={2}>
      <Stack
        className="side-section-head"
        direction="horizontal"
        hAlign="between"
        vAlign="center">
        <Text type="label" color="secondary">
          本章注入 · {bundles.length}
        </Text>
        <Text type="supporting" color="secondary">
          AI 现在知道的设定
        </Text>
      </Stack>
      {bundles.length === 0 ? (
        <Text type="supporting" color="secondary">
          还没有会被注入的实体。把实体设为常驻，或在正文里提到它。
        </Text>
      ) : (
        <List density="compact" edge="outset">
          {bundles.map((bundle) => (
            <ListItem
              key={bundle.entity.id}
              itemKey={bundle.entity.id}
              label={
                bundle.entity.isPinned
                  ? `${bundle.entity.name} · 常驻`
                  : bundle.entity.name
              }
              startContent={
                <Text type="supporting" color="secondary">
                  {CATEGORY_LABEL[bundle.entity.category]}
                </Text>
              }
              endContent={
                <Text type="supporting" color="secondary">
                  {bundle.relations.length > 0 ? `关系 ${bundle.relations.length}` : ''}
                </Text>
              }
            />
          ))}
        </List>
      )}
    </Stack>
  );
}
