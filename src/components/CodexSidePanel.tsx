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
import { CodexCandidateCard } from './CodexCandidateCard';
import { CATEGORY_LABEL } from './codexLabels';
import type { CodexProposal } from '../api/types';

/** 右栏「设定」tab：上半是本章注入预览，下半是待确认候选。 */
export function CodexSidePanel() {
  const book = useWorkspaceStore(selectSelectedBook);
  const chapter = useWorkspaceStore(selectSelectedChapter);
  const content = useEditorStore((state) => state.content);
  const loadBook = useCodexStore((state) => state.loadBook);
  const loadPreview = useCodexStore((state) => state.loadPreview);
  const decideProposal = useCodexStore((state) => state.decideProposal);
  const preview = useCodexStore((state) => state.preview);
  const entities = useCodexStore((state) => state.entities);
  const proposals = useCodexStore((state) => state.proposals);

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
          选一本书并打开章节后，这里会显示本章注入的设定与待确认提案。
        </Text>
      </Stack>
    );
  }

  const refreshPreview = () => {
    const tail = `${chapter.title}\n${content.slice(-2000)}`;
    void loadPreview(chapter.id, tail);
  };

  const confirm = (proposal: CodexProposal, patch: Parameters<typeof decideProposal>[3]) => {
    void decideProposal(book.id, proposal.id, true, patch).then(refreshPreview);
  };
  const discard = (proposal: CodexProposal) => {
    void decideProposal(book.id, proposal.id, false).then(refreshPreview);
  };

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

      <Stack
        className="side-section-head"
        direction="horizontal"
        hAlign="between"
        vAlign="center">
        <Text type="label" color="secondary">
          待确认 · {proposals.length}
        </Text>
      </Stack>
      {proposals.length === 0 ? (
        <Text type="supporting" color="secondary">
          暂无提案。用对话里的「取设定」扫描本章，AI 的提议会先到这里等你确认。
        </Text>
      ) : (
        proposals.map((proposal) => (
          <CodexCandidateCard
            key={proposal.id}
            proposal={proposal}
            duplicateName={
              proposal.duplicateOf
                ? entities.find((entity) => entity.id === proposal.duplicateOf)?.name ?? null
                : null
            }
            onConfirm={(patch) => confirm(proposal, patch)}
            onDiscard={() => discard(proposal)}
          />
        ))
      )}
    </Stack>
  );
}
