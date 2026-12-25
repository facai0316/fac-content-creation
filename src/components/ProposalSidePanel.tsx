import { useEffect, useMemo, useState } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Text } from '@astryxdesign/core/Text';
import { Icon } from '@astryxdesign/core/Icon';
import { Button } from '@astryxdesign/core/Button';
import { useToast } from '@astryxdesign/core/Toast';
import { BookOpenIcon, ChevronDownIcon } from '@heroicons/react/24/outline';
import { errorMessage } from '../api/client';
import { useMaintenanceTimer } from '../hooks/useMaintenanceTimer';
import {
  selectSelectedBook,
  selectSelectedChapter,
  useWorkspaceStore,
} from '../stores/workspaceStore';
import { useCodexStore } from '../stores/codexStore';
import { useProposalStore } from '../stores/proposalStore';
import { CodexCandidateCard } from './CodexCandidateCard';
import type { CodexInboxGroup, CodexProposal } from '../api/types';

/** 入账类型 → 展示名。 */
const LEDGER_KIND_LABEL: Record<string, string> = {
  fact: '事实',
  state: '状态',
  thread_beat: '剧情推进',
  summary: '章摘要',
  timeline: '时间线',
  other: '账目',
};

/** 命中锁定规则时返回原因；可正常确认时返回 null。口径与后端 check_locked 一致。 */
function lockedReason(
  proposal: CodexProposal,
  ctx: {
    entities: ReturnType<typeof useCodexStore.getState>['entities'];
    facts: ReturnType<typeof useCodexStore.getState>['facts'];
    relations: ReturnType<typeof useCodexStore.getState>['relations'];
  },
): string | null {
  const { payload } = proposal;
  const byName = (name: string) =>
    ctx.entities.find((entity) => entity.name === name.trim()) ?? null;
  switch (payload.type) {
    case 'fact_close': {
      const entity = payload.entityName ? byName(payload.entityName) : null;
      if (payload.entityName && !entity) return null;
      const hit = ctx.facts.find(
        (fact) =>
          fact.text === payload.text.trim() &&
          fact.locked &&
          (entity ? fact.entityId === entity.id : true),
      );
      return hit ? `事实「${hit.text}」已锁定，不能关闭或修改` : null;
    }
    case 'entity_edit': {
      const entity = byName(payload.name);
      if (!entity) return null;
      let locked: string[] = [];
      try {
        locked = JSON.parse(entity.lockedFields) as string[];
      } catch {
        locked = [];
      }
      const touched = [
        payload.newName != null ? 'name' : null,
        payload.category != null ? 'category' : null,
        payload.aliases != null ? 'aliases' : null,
        payload.summary != null ? 'summary' : null,
      ].filter((item): item is string => item !== null);
      const field = touched.find((item) => locked.includes(item));
      return field
        ? `实体「${entity.name}」的字段 ${field} 已锁定，不能修改`
        : null;
    }
    case 'relation_edit':
    case 'relation_delete': {
      const from = byName(payload.fromName);
      const to = byName(payload.toName);
      if (!from || !to) return null;
      const hit = ctx.relations.find(
        (relation) =>
          ((relation.fromId === from.id && relation.toId === to.id) ||
            (relation.fromId === to.id && relation.toId === from.id)) &&
          relation.relation === payload.relation.trim() &&
          relation.toChapter === null &&
          relation.locked,
      );
      return hit ? `关系「${hit.relation}」已锁定，不能修改或删除` : null;
    }
    default:
      return null;
  }
}

/** 收件箱章分组：每条显示摘要与原句，支持撤销本条 / 整章撤销 / 整章保留。 */
function LedgerGroup({
  group,
  onUndoEntry,
  onUndoChapter,
  onKeepChapter,
}: {
  group: CodexInboxGroup;
  onUndoEntry: (entryId: string) => void;
  onUndoChapter: (group: CodexInboxGroup) => void;
  onKeepChapter: (group: CodexInboxGroup) => void;
}) {
  const entries = group.entries.filter((entry) => entry.status === 'posted');
  return (
    <Stack direction="vertical" gap={1}>
      <Stack direction="horizontal" gap={1} vAlign="center" hAlign="between">
        <Text type="label" color="secondary">
          第 {group.chapterNo} 章 · {entries.length} 条
        </Text>
        <Stack direction="horizontal" gap={0.5}>
          <Button
            label="整章撤销"
            size="sm"
            variant="ghost"
            onClick={() => onUndoChapter(group)}
          />
          <Button
            label="整章保留"
            size="sm"
            variant="ghost"
            onClick={() => onKeepChapter(group)}
          />
        </Stack>
      </Stack>
      {entries.map((entry) => (
        <Stack
          key={entry.id}
          className="codex-card ledger-row"
          direction="vertical"
          gap={0.5}>
          <Stack direction="horizontal" gap={1.5} vAlign="center" hAlign="between">
            <Text type="supporting" color="secondary">
              {LEDGER_KIND_LABEL[entry.kind] ?? entry.kind}
            </Text>
            <Button
              label="撤销本条"
              size="sm"
              variant="ghost"
              onClick={() => onUndoEntry(entry.id)}
            />
          </Stack>
          <Text type="body">{entry.summary}</Text>
          {entry.evidence ? (
            <Text type="supporting" color="secondary" className="ledger-evidence">
              原句：{entry.evidence}
            </Text>
          ) : null}
        </Stack>
      ))}
    </Stack>
  );
}

/** 右栏「提案」tab：默认是变更日志（本章入了哪些账，可撤销），
    待确认区只留改已有 / 关闭 / 新建实体三类。 */
export function ProposalSidePanel() {
  // 维护耗时埋点：处理提案分项。
  useMaintenanceTimer('proposal');
  const book = useWorkspaceStore(selectSelectedBook);
  const chapter = useWorkspaceStore(selectSelectedChapter);
  const loadBook = useProposalStore((state) => state.loadBook);
  const decideProposal = useProposalStore((state) => state.decideProposal);
  const decideAll = useProposalStore((state) => state.decideAll);
  const suppressProposal = useProposalStore((state) => state.suppressProposal);
  const undoLedger = useProposalStore((state) => state.undoLedger);
  const undoChapter = useProposalStore((state) => state.undoChapter);
  const keepChapter = useProposalStore((state) => state.keepChapter);
  const proposals = useProposalStore((state) => state.proposals);
  const inbox = useProposalStore((state) => state.inbox);
  const entities = useCodexStore((state) => state.entities);
  const facts = useCodexStore((state) => state.facts);
  const relations = useCodexStore((state) => state.relations);
  // 确认/撤销会把提案物化进账本，刷新设定集数据。
  const reloadCodex = useCodexStore((state) => state.loadBook);
  const showToast = useToast();

  // 「待查」组默认折叠：不阻塞续写，点开才看。
  const [isStaleOpen, setIsStaleOpen] = useState(false);

  useEffect(() => {
    void loadBook(book?.id ?? null);
  }, [book?.id, loadBook]);

  const lockCtx = useMemo(() => ({ entities, facts, relations }), [entities, facts, relations]);

  if (!book || !chapter) {
    return (
      <Stack className="side-empty" hAlign="center" vAlign="center" gap={2}>
        <Icon icon={BookOpenIcon} size="sm" color="secondary" />
        <Text type="supporting" color="secondary">
          选一本书并打开章节后，定稿入账记录与提议会显示在这里。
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

  const activeGroups = inbox.filter(
    (group) => !group.stale && group.entries.some((entry) => entry.status === 'posted'),
  );
  const staleGroups = inbox.filter(
    (group) => group.stale && group.entries.some((entry) => entry.status === 'posted'),
  );

  const confirm = async (
    proposal: CodexProposal,
    patch: Parameters<typeof decideProposal>[3],
  ) => {
    try {
      await decideProposal(book.id, proposal.id, true, patch);
      void reloadCodex(book.id);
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
  const suppress = async (proposal: CodexProposal) => {
    try {
      await suppressProposal(book.id, proposal.id);
    } catch (err) {
      reportError(err);
    }
  };
  // 一键确认跳过命中锁定规则的提案（后端也会拒绝），一键丢弃处理全部。
  const confirmAll = async () => {
    const ids = proposals
      .filter((proposal) => !lockedReason(proposal, lockCtx))
      .map((proposal) => proposal.id);
    if (ids.length === 0) return;
    try {
      const count = await decideAll(book.id, ids, true);
      void reloadCodex(book.id);
      showToast({ body: `已确认 ${count} 条提案`, type: 'info', uniqueID: 'codex-batch' });
    } catch (err) {
      reportError(err);
    }
  };
  const discardAll = async () => {
    if (proposals.length === 0) return;
    try {
      const count = await decideAll(
        book.id,
        proposals.map((proposal) => proposal.id),
        false,
      );
      showToast({ body: `已丢弃 ${count} 条提案`, type: 'info', uniqueID: 'codex-batch' });
    } catch (err) {
      reportError(err);
    }
  };
  const undoEntry = async (entryId: string) => {
    try {
      await undoLedger(entryId);
      void reloadCodex(book.id);
    } catch (err) {
      reportError(err);
    }
  };
  const undoWholeChapter = async (group: CodexInboxGroup) => {
    try {
      const count = await undoChapter(book.id, group.chapterId);
      void reloadCodex(book.id);
      showToast({ body: `已撤销 ${count} 条`, type: 'info', uniqueID: 'codex-inbox' });
    } catch (err) {
      reportError(err);
    }
  };
  const keepWholeChapter = async (group: CodexInboxGroup) => {
    try {
      await keepChapter(book.id, group.chapterId);
      void reloadCodex(book.id);
    } catch (err) {
      reportError(err);
    }
  };

  const empty = activeGroups.length === 0 && staleGroups.length === 0 && proposals.length === 0;

  return (
    <Stack direction="vertical" gap={2}>
      {empty ? (
        <Text type="supporting" color="secondary">
          暂无记录。章节定稿后，本章自动入账的条目会按章列在这里；需要确认的变更单独标出。
        </Text>
      ) : null}

      {activeGroups.map((group) => (
        <LedgerGroup
          key={group.chapterId}
          group={group}
          onUndoEntry={(id) => void undoEntry(id)}
          onUndoChapter={(item) => void undoWholeChapter(item)}
          onKeepChapter={(item) => void keepWholeChapter(item)}
        />
      ))}

      {staleGroups.length > 0 ? (
        <Stack direction="vertical" gap={1}>
          <Button
            label={`待查 · ${staleGroups.length} 章`}
            size="sm"
            variant="ghost"
            icon={
              <Icon
                icon={ChevronDownIcon}
                size="xsm"
                color="inherit"
                style={{
                  transform: isStaleOpen ? 'rotate(180deg)' : 'none',
                  transition: 'transform var(--duration-fast) var(--ease-standard)',
                }}
              />
            }
            onClick={() => setIsStaleOpen((open) => !open)}
          />
          {isStaleOpen ? (
            staleGroups.map((group) => (
              <LedgerGroup
                key={group.chapterId}
                group={group}
                onUndoEntry={(id) => void undoEntry(id)}
                onUndoChapter={(item) => void undoWholeChapter(item)}
                onKeepChapter={(item) => void keepWholeChapter(item)}
              />
            ))
          ) : (
            <Text type="supporting" color="secondary">
              超过 10 章未处理的入账记录折叠在这里，不阻塞续写。
            </Text>
          )}
        </Stack>
      ) : null}

      {proposals.length > 0 ? (
        <Stack direction="vertical" gap={1}>
          <Stack
            className="side-section-head"
            direction="horizontal"
            hAlign="between"
            vAlign="center">
            <Text type="label" color="secondary">
              待确认 · {proposals.length}
            </Text>
            <Stack direction="horizontal" gap={0.5}>
              <Button
                label="一键确认"
                size="sm"
                variant="ghost"
                onClick={() => void confirmAll()}
              />
              <Button
                label="一键丢弃"
                size="sm"
                variant="ghost"
                onClick={() => void discardAll()}
              />
            </Stack>
          </Stack>
          {proposals.map((proposal) => {
            const reason = lockedReason(proposal, lockCtx);
            return (
              <CodexCandidateCard
                key={proposal.id}
                proposal={proposal}
                duplicateName={
                  proposal.duplicateOf
                    ? entities.find((entity) => entity.id === proposal.duplicateOf)?.name ?? null
                    : null
                }
                lockedReason={reason}
                onConfirm={(patch) => void confirm(proposal, patch)}
                onDiscard={() => void discard(proposal)}
                onSuppress={() => void suppress(proposal)}
              />
            );
          })}
        </Stack>
      ) : null}
    </Stack>
  );
}
