/** 剧情线页签：矛盾 / 伏笔 / 看点三列，每条显示状态、埋设章、到期章与推进记录。
    新增入口收拢到 CodexPage header 的「+」图标按钮，类型在编辑弹窗里选。 */
import { useEffect, useState } from 'react';
import type { CSSProperties } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { TextArea } from '@astryxdesign/core/TextArea';
import { Selector } from '@astryxdesign/core/Selector';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { Icon } from '@astryxdesign/core/Icon';
import { useToast } from '@astryxdesign/core/Toast';
import { errorMessage } from '../../api/client';
import type { CodexThread } from '../../api/types';
import {
  selectSelectedBook,
  useWorkspaceStore,
} from '../../stores/workspaceStore';
import { useCodexStore } from '../../stores/codexStore';
import { useUiStore } from '../../stores/uiStore';
import { THREAD_KINDS, THREAD_KIND_LABEL, THREAD_STATUSES, THREAD_STATUS_LABEL, threadChapterLine } from './shared';
import { ToneBadge, type BadgeColor } from '../ToneBadge';
import { PencilSquareIcon, TrashIcon } from '@heroicons/react/24/outline';

/** 剧情线状态 → 徽标底色：进行中蓝、推进中琥珀、已收口绿、已放弃红、已交付紫。 */
const THREAD_STATUS_TONE: Record<string, BadgeColor> = {
  open: 'blue',
  advancing: 'amber',
  paid_off: 'green',
  abandoned: 'red',
  delivered: 'violet',
};

/** 剧情线编辑弹窗载荷。 */
type ThreadDraft = {
  id: string | null;
  kind: string;
  title: string;
  summary: string;
  parties: string;
  status: string;
  plantedChapterId: string | null;
  dueChapterId: string | null;
};

const emptyDraft = (kind: string): ThreadDraft => ({
  id: null,
  kind,
  title: '',
  summary: '',
  parties: '',
  status: 'open',
  plantedChapterId: null,
  dueChapterId: null,
});

export function ThreadsTab() {
  const book = useWorkspaceStore(selectSelectedBook);
  const chapters = useWorkspaceStore((state) => state.chapters);
  const threads = useCodexStore((state) => state.threads);
  const entities = useCodexStore((state) => state.entities);
  const saveThread = useCodexStore((state) => state.saveThread);
  const deleteThread = useCodexStore((state) => state.deleteThread);
  const showToast = useToast();
  const [draft, setDraft] = useState<ThreadDraft | null>(null);

  const report = (err: unknown) =>
    showToast({ body: errorMessage(err), type: 'error', uniqueID: 'codex-thread' });

  const openDraft = (thread: CodexThread | null, kind: string) => {
    if (!thread) {
      setDraft(emptyDraft(kind));
      return;
    }
    setDraft({
      id: thread.id,
      kind: thread.kind,
      title: thread.title,
      summary: thread.summary,
      parties: thread.parties
        .map((id) => entities.find((entity) => entity.id === id)?.name ?? id)
        .join('、'),
      status: thread.status,
      plantedChapterId: thread.plantedChapterId,
      dueChapterId: thread.dueChapterId,
    });
  };

  // 页头「新增剧情线」信号：「+」按钮在 CodexPage header，这里打开空白编辑弹窗（类型在表单里选）。
  const codexAddSignal = useUiStore((state) => state.codexAddSignal);
  const consumeCodexAdd = useUiStore((state) => state.consumeCodexAdd);
  useEffect(() => {
    if (codexAddSignal?.target === 'thread') {
      consumeCodexAdd();
      // eslint-disable-next-line react/set-state-in-effect -- 消费页头新增信号打开弹窗
      openDraft(null, THREAD_KINDS[0]);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- openDraft 是组件内即时函数，信号消费只需触发一次
  }, [codexAddSignal, consumeCodexAdd]);

  const submit = async () => {
    if (!book || !draft) return;
    try {
      await saveThread(book.id, {
        id: draft.id,
        kind: draft.kind,
        title: draft.title.trim(),
        summary: draft.summary.trim() || null,
        parties: draft.parties
          .split(/[、,，]/)
          .map((name) => name.trim())
          .filter(Boolean)
          .map((name) => entities.find((entity) => entity.name === name)?.id ?? null)
          .filter((id): id is string => id !== null),
        status: draft.status,
        plantedChapterId: draft.plantedChapterId,
        dueChapterId: draft.dueChapterId,
      });
      setDraft(null);
      showToast({ body: '剧情线已保存', type: 'info', uniqueID: 'codex-thread' });
    } catch (err) {
      report(err);
    }
  };

  const chapterOptions = chapters.map((chapter) => ({
    value: chapter.id,
    label: `第 ${chapter.orderIndex + 1} 章`,
  }));

  return (
    <Stack className="thread-columns" direction="horizontal" gap={3}>
      {THREAD_KINDS.map((kind) => {
        const items = threads.filter((thread) => thread.kind === kind);
        return (
          <Stack key={kind} className="thread-col" direction="vertical" gap={2}>
            <Stack direction="horizontal" hAlign="between" vAlign="center">
              <Text type="label" color="secondary">
                {THREAD_KIND_LABEL[kind]} · {items.length}
              </Text>
            </Stack>
            {items.length === 0 ? (
              <Text type="supporting" color="secondary">
                还没有{THREAD_KIND_LABEL[kind]}。
              </Text>
            ) : (
              items.map((thread) => {
                const tone = THREAD_STATUS_TONE[thread.status] ?? 'blue';
                return (
                  <Stack
                    key={thread.id}
                    className="codex-card ledger-row"
                    direction="vertical"
                    gap={0.5}
                    style={
                      {
                        '--card-tone': `rgba(var(--semi-${tone}-0), 1)`,
                        '--card-tone-deep': `rgba(var(--semi-${tone}-8), 1)`,
                      } as CSSProperties
                    }>
                  {/* 标题在左、状态徽标在右。 */}
                  <Stack direction="horizontal" gap={1.5} vAlign="center" hAlign="between">
                    <Text type="body" weight="medium" className="codex-card-title">
                      {thread.title}
                    </Text>
                    <ToneBadge
                      color={tone}
                      label={THREAD_STATUS_LABEL[thread.status] ?? thread.status}
                    />
                  </Stack>
                  {thread.summary ? (
                    <Text type="supporting" color="secondary" className="codex-card-preview">
                      {thread.summary}
                    </Text>
                  ) : null}
                  <Text type="supporting" color="secondary">
                    {threadChapterLine(chapters, thread)}
                  </Text>
                  {thread.beats.length > 0 ? (
                    <Stack direction="vertical" gap={0.5}>
                      {thread.beats.map((beat, index) => {
                        const beatNo = chapters.find(
                          (chapter) => chapter.id === beat.chapterId,
                        )?.orderIndex;
                        return (
                          <Text key={index} type="supporting" color="secondary">
                            推进：{beatNo != null ? `第 ${beatNo + 1} 章 · ` : ''}
                            {beat.note}
                          </Text>
                        );
                      })}
                    </Stack>
                  ) : null}
                  {/* 编辑 / 删除：图标按钮钉在右下角；删除为幽灵态危险按钮（红色图标，无底色）。 */}
                  <Stack className="codex-card-foot" direction="horizontal" gap={0.5} hAlign="end">
                    <Button
                      label="编辑"
                      isIconOnly
                      size="sm"
                      variant="ghost"
                      tooltip="编辑"
                      icon={<Icon icon={PencilSquareIcon} size="xsm" color="inherit" />}
                      onClick={() => openDraft(thread, thread.kind)}
                    />
                    <Button
                      label="删除"
                      isIconOnly
                      size="sm"
                      variant="ghost"
                      tooltip="删除"
                      icon={<Icon icon={TrashIcon} size="xsm" color="error" />}
                      onClick={() => void deleteThread(thread.id).catch(report)}
                    />
                  </Stack>
                </Stack>
                );
              })
            )}
          </Stack>
        );
      })}

      <Dialog
        isOpen={draft !== null}
        onOpenChange={(open) => !open && setDraft(null)}
        width={460}
        padding={4}
        purpose="form">
        {draft ? (
          <Stack direction="vertical" gap={3}>
            <DialogHeader
              title={draft.id ? '编辑剧情线' : '新增剧情线'}
              onOpenChange={(open) => !open && setDraft(null)}
              hasDivider
            />
            <Selector
              label="类型"
              options={THREAD_KINDS.map((value) => ({ value, label: THREAD_KIND_LABEL[value] }))}
              value={draft.kind}
              onChange={(value) => setDraft((item) => (item ? { ...item, kind: value ?? 'hook' } : item))}
            />
            <TextInput
              label="标题"
              value={draft.title}
              onChange={(title) => setDraft((item) => (item ? { ...item, title } : item))}
            />
            <TextArea
              label="一句话概述"
              value={draft.summary}
              onChange={(summary) => setDraft((item) => (item ? { ...item, summary } : item))}
              rows={3}
            />
            <TextInput
              label="当事人（实体名，、分隔）"
              value={draft.parties}
              onChange={(parties) => setDraft((item) => (item ? { ...item, parties } : item))}
            />
            <Selector
              label="状态"
              options={THREAD_STATUSES.map((value) => ({ value, label: THREAD_STATUS_LABEL[value] }))}
              value={draft.status}
              onChange={(value) => setDraft((item) => (item ? { ...item, status: value ?? 'open' } : item))}
            />
            <Stack className="chapter-range-row" direction="horizontal" gap={2}>
              <Selector
                label="埋设章"
                hasClear
                options={chapterOptions}
                value={draft.plantedChapterId}
                onChange={(value) =>
                  setDraft((item) => (item ? { ...item, plantedChapterId: value } : item))
                }
              />
              <Selector
                label="到期章"
                hasClear
                options={chapterOptions}
                value={draft.dueChapterId}
                onChange={(value) => setDraft((item) => (item ? { ...item, dueChapterId: value } : item))}
              />
            </Stack>
            <Stack direction="horizontal" gap={2} hAlign="end">
              <Button label="取消" size="sm" onClick={() => setDraft(null)} />
              <Button label="保存" size="sm" variant="primary" onClick={() => void submit()} />
            </Stack>
          </Stack>
        ) : null}
      </Dialog>
    </Stack>
  );
}
