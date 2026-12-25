/** 前情页签：卷计划列表 + 章摘要列表。 */
import { useState } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { Icon } from '@astryxdesign/core/Icon';
import { TextInput } from '@astryxdesign/core/TextInput';
import { TextArea } from '@astryxdesign/core/TextArea';
import { Selector } from '@astryxdesign/core/Selector';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { PlusIcon } from '@heroicons/react/24/outline';
import { useToast } from '@astryxdesign/core/Toast';
import { errorMessage } from '../../api/client';
import type { CodexVolumePlan } from '../../api/types';
import {
  selectSelectedBook,
  useWorkspaceStore,
} from '../../stores/workspaceStore';
import { useChapterPlanStore } from '../../stores/chapterPlanStore';
import { chapterNoOf, intervalLabel } from './shared';

type VolumeDraft = {
  id: string | null;
  title: string;
  fromChapterId: string | null;
  toChapterId: string | null;
  goal: string;
  plannedEnding: string;
  tone: string;
};

const emptyDraft = (): VolumeDraft => ({
  id: null,
  title: '',
  fromChapterId: null,
  toChapterId: null,
  goal: '',
  plannedEnding: '',
  tone: '',
});

export function RecapTab() {
  const book = useWorkspaceStore(selectSelectedBook);
  const chapters = useWorkspaceStore((state) => state.chapters);
  const volumePlans = useChapterPlanStore((state) => state.volumePlans);
  const summaries = useChapterPlanStore((state) => state.summaries);
  const saveVolumePlan = useChapterPlanStore((state) => state.saveVolumePlan);
  const deleteVolumePlan = useChapterPlanStore((state) => state.deleteVolumePlan);
  const showToast = useToast();
  const [draft, setDraft] = useState<VolumeDraft | null>(null);

  const report = (err: unknown) =>
    showToast({ body: errorMessage(err), type: 'error', uniqueID: 'codex-recap' });

  const chapterOptions = chapters.map((chapter) => ({
    value: chapter.id,
    label: `第 ${chapter.orderIndex + 1} 章`,
  }));

  const openDraft = (plan: CodexVolumePlan | null) => {
    if (!plan) {
      setDraft(emptyDraft());
      return;
    }
    setDraft({
      id: plan.id,
      title: plan.title,
      fromChapterId: plan.fromChapterId,
      toChapterId: plan.toChapterId,
      goal: plan.goal,
      plannedEnding: plan.plannedEnding,
      tone: plan.tone,
    });
  };

  const submit = async () => {
    if (!book || !draft) return;
    try {
      await saveVolumePlan(book.id, {
        id: draft.id,
        title: draft.title.trim(),
        fromChapterId: draft.fromChapterId,
        toChapterId: draft.toChapterId,
        goal: draft.goal.trim() || null,
        plannedEnding: draft.plannedEnding.trim() || null,
        tone: draft.tone.trim() || null,
      });
      setDraft(null);
      showToast({ body: '卷计划已保存', type: 'info', uniqueID: 'codex-recap' });
    } catch (err) {
      report(err);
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
          卷计划 · {volumePlans.length}
        </Text>
        <Button
          label="新增卷计划"
          isIconOnly
          size="sm"
          variant="ghost"
          tooltip="新增卷计划"
          icon={<Icon icon={PlusIcon} size="xsm" color="inherit" />}
          onClick={() => openDraft(null)}
        />
      </Stack>
      {volumePlans.length === 0 ? (
        <Text type="supporting" color="secondary">
          还没有卷计划。卷目标与基调会注入续写提示的「前情」段。
        </Text>
      ) : (
        volumePlans.map((plan) => (
          <Stack key={plan.id} className="codex-card ledger-row" direction="vertical" gap={0.5}>
            <Stack direction="horizontal" gap={1.5} vAlign="center" hAlign="between">
              <Text type="body" weight="medium">
                {plan.title}
              </Text>
              <Stack direction="horizontal" gap={0.5}>
                <Button label="编辑" size="sm" variant="ghost" onClick={() => openDraft(plan)} />
                <Button
                  label="删除"
                  size="sm"
                  variant="ghost"
                  onClick={() => void deleteVolumePlan(plan.id).catch(report)}
                />
              </Stack>
            </Stack>
            <Text type="supporting" color="secondary">
              {intervalLabel(chapters, plan.fromChapterId, plan.toChapterId)}
              {plan.tone ? ` · 基调：${plan.tone}` : ''}
            </Text>
            {plan.goal ? (
              <Text type="supporting" color="secondary">
                目标：{plan.goal}
              </Text>
            ) : null}
            {plan.plannedEnding ? (
              <Text type="supporting" color="secondary">
                预定收束：{plan.plannedEnding}
              </Text>
            ) : null}
          </Stack>
        ))
      )}

      <Stack className="side-section-head" direction="horizontal">
        <Text type="label" color="secondary">
          章摘要 · {summaries.length}
        </Text>
      </Stack>
      {summaries.length === 0 ? (
        <Text type="supporting" color="secondary">
          还没有章摘要。章节定稿后会自动生成；上一章摘要注入续写提示。
        </Text>
      ) : (
        summaries.map((summary) => (
          <Stack key={summary.chapterId} className="codex-card ledger-row" direction="vertical" gap={0.5}>
            <Stack direction="horizontal" gap={1.5} vAlign="center">
              <Text type="label" color="secondary">
                第 {chapterNoOf(chapters, summary.chapterId) ?? '?'} 章
              </Text>
              {summary.endingMood ? (
                <Text type="supporting" color="secondary">
                  情绪落点：{summary.endingMood}
                </Text>
              ) : null}
            </Stack>
            <Text type="body">{summary.summary}</Text>
            {summary.threadsTouched.length > 0 ? (
              <Text type="supporting" color="secondary">
                推进的剧情线：{summary.threadsTouched.join('、')}
              </Text>
            ) : null}
          </Stack>
        ))
      )}

      <Dialog
        isOpen={draft !== null}
        onOpenChange={(open) => !open && setDraft(null)}
        width={460}
        padding={4}
        purpose="form">
        {draft ? (
          <Stack direction="vertical" gap={3}>
            <DialogHeader
              title={draft.id ? '编辑卷计划' : '新增卷计划'}
              onOpenChange={(open) => !open && setDraft(null)}
              hasDivider
            />
            <TextInput
              label="标题"
              value={draft.title}
              onChange={(title) => setDraft((item) => (item ? { ...item, title } : item))}
            />
            <Stack direction="horizontal" gap={2}>
              <Selector
                label="起始章"
                hasClear
                options={chapterOptions}
                value={draft.fromChapterId}
                onChange={(value) => setDraft((item) => (item ? { ...item, fromChapterId: value } : item))}
              />
              <Selector
                label="结束章"
                hasClear
                options={chapterOptions}
                value={draft.toChapterId}
                onChange={(value) => setDraft((item) => (item ? { ...item, toChapterId: value } : item))}
              />
            </Stack>
            <TextArea
              label="卷目标"
              value={draft.goal}
              onChange={(goal) => setDraft((item) => (item ? { ...item, goal } : item))}
              rows={3}
            />
            <TextArea
              label="预定收束"
              value={draft.plannedEnding}
              onChange={(plannedEnding) => setDraft((item) => (item ? { ...item, plannedEnding } : item))}
              rows={3}
            />
            <TextInput
              label="基调"
              value={draft.tone}
              onChange={(tone) => setDraft((item) => (item ? { ...item, tone } : item))}
            />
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
