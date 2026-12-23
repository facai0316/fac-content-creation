import { useEffect } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Text } from '@astryxdesign/core/Text';
import { Icon } from '@astryxdesign/core/Icon';
import { useToast } from '@astryxdesign/core/Toast';
import { BookOpenIcon } from '@heroicons/react/24/outline';
import { errorMessage } from '../api/client';
import {
  selectSelectedBook,
  selectSelectedChapter,
  useWorkspaceStore,
} from '../stores/workspaceStore';
import { useCodexStore } from '../stores/codexStore';
import { CodexCandidateCard } from './CodexCandidateCard';
import type { CodexProposal } from '../api/types';

/** 右栏「提案」tab：AI 扫描产出的设定提案，确认后才进设定集。 */
export function ProposalSidePanel() {
  const book = useWorkspaceStore(selectSelectedBook);
  const chapter = useWorkspaceStore(selectSelectedChapter);
  const loadBook = useCodexStore((state) => state.loadBook);
  const decideProposal = useCodexStore((state) => state.decideProposal);
  const entities = useCodexStore((state) => state.entities);
  const proposals = useCodexStore((state) => state.proposals);

  // 确认/丢弃失败用 Toast 报出来：比如条目依赖的实体提案还没确认，静默
  // 吞掉会变成「点了没反应」。error 类型默认不自动消失，避免错过。
  // Hook 必须无条件调用，早退分支放在所有 Hook 之后。
  const showToast = useToast();

  // 换书/打开 tab 时加载提案数据。
  useEffect(() => {
    void loadBook(book?.id ?? null);
  }, [book?.id, loadBook]);

  if (!book || !chapter) {
    return (
      <Stack className="side-empty" hAlign="center" vAlign="center" gap={2}>
        <Icon icon={BookOpenIcon} size="sm" color="secondary" />
        <Text type="supporting" color="secondary">
          选一本书并打开章节后，AI 的提议会先到这里等你确认。
        </Text>
      </Stack>
    );
  }

  const reportError = (err: unknown) => {
    showToast({
      body: errorMessage(err),
      type: 'error',
      uniqueID: 'codex-proposal-error',
    });
  };

  const confirm = async (
    proposal: CodexProposal,
    patch: Parameters<typeof decideProposal>[3],
  ) => {
    try {
      await decideProposal(book.id, proposal.id, true, patch);
    } catch (err) {
      reportError(err);
    }
  };
  const discard = async (proposal: CodexProposal) => {
    try {
      await decideProposal(book.id, proposal.id, false);
    } catch (err) {
      reportError(err);
    }
  };

  return (
    <Stack direction="vertical" gap={2}>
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
