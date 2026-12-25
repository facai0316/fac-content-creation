/** 时间线页签：每章一行，故事内时间、事件与不可逆变化可直接修改保存。 */
import { useState } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useToast } from '@astryxdesign/core/Toast';
import { errorMessage } from '../../api/client';
import { useMaintenanceTimer } from '../../hooks/useMaintenanceTimer';
import type { CodexTimeline } from '../../api/types';
import {
  selectSelectedBook,
  useWorkspaceStore,
} from '../../stores/workspaceStore';
import { useChapterPlanStore } from '../../stores/chapterPlanStore';

/** 一行时间线：草稿与保存。 */
function TimelineRow({ row }: { row: CodexTimeline }) {
  const book = useWorkspaceStore(selectSelectedBook);
  const chapters = useWorkspaceStore((state) => state.chapters);
  const saveTimeline = useChapterPlanStore((state) => state.saveTimeline);
  const showToast = useToast();

  const chapter = chapters.find((item) => item.id === row.chapterId);
  const [storyTime, setStoryTime] = useState(row.storyTime);
  // events 是 JSON 数组原文；编辑时用「、」分隔的纯文本，保存时转回数组。
  const [eventsText, setEventsText] = useState(
    (() => {
      try {
        return (JSON.parse(row.events) as string[]).join('、');
      } catch {
        return row.events;
      }
    })(),
  );
  const [outcome, setOutcome] = useState(row.outcome);
  const [dirty, setDirty] = useState(false);

  const touch = () => setDirty(true);

  const save = async () => {
    if (!book) return;
    try {
      await saveTimeline(book.id, {
        chapterId: row.chapterId,
        storyTime,
        events: JSON.stringify(
          eventsText
            .split(/[、,，]/)
            .map((item) => item.trim())
            .filter(Boolean),
        ),
        outcome,
      });
      setDirty(false);
      showToast({ body: '时间线已保存', type: 'info', uniqueID: 'codex-timeline' });
    } catch (err) {
      showToast({ body: errorMessage(err), type: 'error', uniqueID: 'codex-timeline' });
    }
  };

  return (
    <Stack className="codex-card ledger-row" direction="vertical" gap={1}>
      <Stack direction="horizontal" gap={1.5} vAlign="center" hAlign="between">
        <Text type="label" color="secondary">
          第 {(chapter?.orderIndex ?? 0) + 1} 章{chapter ? ` · ${chapter.title}` : ''}
        </Text>
        <Button
          label={dirty ? '保存' : '已保存'}
          size="sm"
          variant={dirty ? 'primary' : 'ghost'}
          isDisabled={!dirty}
          onClick={() => void save()}
        />
      </Stack>
      <Stack direction="horizontal" gap={2} vAlign="end">
        <TextInput
          label="故事内时间"
          size="sm"
          value={storyTime}
          onChange={(value) => {
            setStoryTime(value);
            touch();
          }}
          placeholder="如：第三日黄昏"
        />
        <TextInput
          label="不可逆变化"
          size="sm"
          value={outcome}
          onChange={(value) => {
            setOutcome(value);
            touch();
          }}
          placeholder="本章结束后不能再回到的状态"
        />
      </Stack>
      <TextInput
        label="事件"
        size="sm"
        value={eventsText}
        onChange={(value) => {
          setEventsText(value);
          touch();
        }}
        placeholder="本章事件，、分隔"
      />
    </Stack>
  );
}

export function TimelineTab() {
  // 维护耗时埋点：核时间线分项。
  useMaintenanceTimer('timeline');
  const chapters = useWorkspaceStore((state) => state.chapters);
  const timeline = useChapterPlanStore((state) => state.timeline);

  // 有章节的行按章节顺序排；没有对应章节的孤儿记录排最后。
  const ordered = [...timeline].sort((a, b) => {
    const orderA = chapters.findIndex((chapter) => chapter.id === a.chapterId);
    const orderB = chapters.findIndex((chapter) => chapter.id === b.chapterId);
    return (orderA < 0 ? 999 : orderA) - (orderB < 0 ? 999 : orderB);
  });

  if (ordered.length === 0) {
    return (
      <Text type="supporting" color="secondary">
        还没有时间线记录。章节定稿后会自动抽取故事内时间、事件与不可逆变化。
      </Text>
    );
  }

  return (
    <Stack direction="vertical" gap={1.5}>
      {ordered.map((row) => (
        <TimelineRow key={row.chapterId} row={row} />
      ))}
    </Stack>
  );
}
