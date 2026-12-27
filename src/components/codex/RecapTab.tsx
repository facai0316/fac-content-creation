/** 前情页签：卷计划 / 章摘要 chips 分页，grid 卡片展示。 */
import { useState } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { Icon } from '@astryxdesign/core/Icon';
import { TextInput } from '@astryxdesign/core/TextInput';
import { TextArea } from '@astryxdesign/core/TextArea';
import { Selector } from '@astryxdesign/core/Selector';
import {
  SegmentedControl,
  SegmentedControlItem,
} from '@astryxdesign/core/SegmentedControl';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { PencilSquareIcon, PlusIcon, TrashIcon } from '@heroicons/react/24/outline';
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
  // 分页 chips：卷计划 / 章摘要。
  const [section, setSection] = useState<'plans' | 'summaries'>('plans');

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
      {/* 分页 chips：卷计划 / 章摘要；右侧 + 只在卷计划（章摘要由章节定稿自动生成）。 */}
      <Stack direction="horizontal" gap={1} vAlign="center" hAlign="between">
        <SegmentedControl
          size="sm"
          value={section}
          onChange={(value) => setSection(value as typeof section)}
          label="前情分页">
          <SegmentedControlItem value="plans" label={`卷计划 · ${volumePlans.length}`} />
          <SegmentedControlItem value="summaries" label={`章摘要 · ${summaries.length}`} />
        </SegmentedControl>
        {section === 'plans' ? (
          <Button
            label="新增卷计划"
            isIconOnly
            size="sm"
            variant="ghost"
            tooltip="新增卷计划"
            icon={<Icon icon={PlusIcon} size="xsm" color="inherit" />}
            onClick={() => openDraft(null)}
          />
        ) : null}
      </Stack>

      {section === 'plans' ? (
        volumePlans.length === 0 ? (
          <Text type="supporting" color="secondary">
            还没有卷计划。卷目标与基调会注入续写提示的「前情」段。
          </Text>
        ) : (
          <Stack className="codex-grid" direction="horizontal" gap={2}>
            {volumePlans.map((plan) => (
              <Stack key={plan.id} className="codex-card" direction="vertical" gap={1}>
                <Stack direction="horizontal" gap={1.5} vAlign="center" hAlign="between">
                  <Text type="body" weight="medium" className="codex-card-title">
                    {plan.title}
                  </Text>
                  <Text type="supporting" color="secondary">
                    {intervalLabel(chapters, plan.fromChapterId, plan.toChapterId)}
                  </Text>
                </Stack>
                {plan.tone ? (
                  <Text type="supporting" color="secondary" className="codex-card-preview">
                    基调：{plan.tone}
                  </Text>
                ) : null}
                {plan.goal ? (
                  <Text type="supporting" color="secondary" className="codex-card-preview">
                    目标：{plan.goal}
                  </Text>
                ) : null}
                {plan.plannedEnding ? (
                  <Text type="supporting" color="secondary" className="codex-card-preview">
                    预定收束：{plan.plannedEnding}
                  </Text>
                ) : null}
                <Stack className="codex-card-foot" direction="horizontal" gap={0.5} hAlign="end">
                  <Button
                    label="编辑"
                    isIconOnly
                    size="sm"
                    variant="ghost"
                    tooltip="编辑"
                    icon={<Icon icon={PencilSquareIcon} size="xsm" color="inherit" />}
                    onClick={() => openDraft(plan)}
                  />
                  <Button
                    label="删除"
                    isIconOnly
                    size="sm"
                    variant="ghost"
                    tooltip="删除"
                    icon={<Icon icon={TrashIcon} size="xsm" color="error" />}
                    onClick={() => void deleteVolumePlan(plan.id).catch(report)}
                  />
                </Stack>
              </Stack>
            ))}
          </Stack>
        )
      ) : summaries.length === 0 ? (
        <Text type="supporting" color="secondary">
          还没有章摘要。章节定稿后会自动生成；上一章摘要注入续写提示。
        </Text>
      ) : (
        <Stack className="codex-grid" direction="horizontal" gap={2}>
          {summaries.map((summary) => (
            <Stack key={summary.chapterId} className="codex-card" direction="vertical" gap={1}>
              <Stack direction="horizontal" gap={1.5} vAlign="center" hAlign="between">
                <Text type="body" weight="medium" className="codex-card-title">
                  第 {chapterNoOf(chapters, summary.chapterId) ?? '?'} 章
                </Text>
                {summary.endingMood ? (
                  <Text type="supporting" color="secondary">
                    情绪落点：{summary.endingMood}
                  </Text>
                ) : null}
              </Stack>
              <Text type="body" className="codex-card-preview">
                {summary.summary}
              </Text>
              {summary.threadsTouched.length > 0 ? (
                <Text type="supporting" color="secondary" className="codex-card-preview">
                  推进的剧情线：{summary.threadsTouched.join('、')}
                </Text>
              ) : null}
            </Stack>
          ))}
        </Stack>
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
            <Stack className="chapter-range-row" direction="horizontal" gap={2}>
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
