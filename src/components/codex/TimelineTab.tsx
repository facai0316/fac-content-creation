/** 时间线页签：每章一张 grid 卡片，点击卡片弹出表单编辑故事内时间、事件与不可逆变化。 */
import { useState } from 'react';
import type { CSSProperties } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { TextArea } from '@astryxdesign/core/TextArea';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { useToast } from '@astryxdesign/core/Toast';
import { errorMessage } from '../../api/client';
import { useMaintenanceTimer } from '../../hooks/useMaintenanceTimer';
import type { CodexTimeline } from '../../api/types';
import {
  selectSelectedBook,
  useWorkspaceStore,
} from '../../stores/workspaceStore';
import { useChapterPlanStore } from '../../stores/chapterPlanStore';
import { ToneBadge } from '../ToneBadge';

/** 一行时间线的编辑弹窗：故事内时间、事件（、分隔）、不可逆变化。 */
function TimelineEditDialog({
  row,
  rowLabel,
  onClose,
}: {
  row: CodexTimeline;
  rowLabel: string;
  onClose: () => void;
}) {
  const book = useWorkspaceStore(selectSelectedBook);
  const saveTimeline = useChapterPlanStore((state) => state.saveTimeline);
  const showToast = useToast();

  const [storyTime, setStoryTime] = useState(row.storyTime);
  const [outcome, setOutcome] = useState(row.outcome);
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

  const save = async () => {
    if (!book) return;
    try {
      await saveTimeline(book.id, {
        chapterId: row.chapterId,
        chapterNo: row.chapterId ? undefined : row.chapterNo,
        storyTime,
        events: JSON.stringify(
          eventsText
            .split(/[、,，]/)
            .map((item) => item.trim())
            .filter(Boolean),
        ),
        outcome,
      });
      showToast({ body: '时间线已保存', type: 'info', uniqueID: 'codex-timeline' });
      onClose();
    } catch (err) {
      showToast({ body: errorMessage(err), type: 'error', uniqueID: 'codex-timeline' });
    }
  };

  return (
    <Stack direction="vertical" gap={3}>
      <DialogHeader
        title={`编辑时间线 · ${rowLabel}`}
        onOpenChange={(open) => !open && onClose()}
        hasDivider
      />
      <TextInput
        label="故事内时间"
        value={storyTime}
        onChange={setStoryTime}
        placeholder="如：第三日黄昏"
      />
      <TextArea
        label="事件（、分隔）"
        value={eventsText}
        onChange={setEventsText}
        rows={5}
        placeholder="本章事件，、分隔"
      />
      <TextInput
        label="不可逆变化"
        value={outcome}
        onChange={setOutcome}
        placeholder="本章结束后不能再回到的状态"
      />
      <Stack direction="horizontal" gap={2} hAlign="end">
        <Button label="取消" size="sm" onClick={onClose} />
        <Button label="保存" size="sm" variant="primary" onClick={() => void save()} />
      </Stack>
    </Stack>
  );
}

export function TimelineTab() {
  // 维护耗时埋点：核时间线分项。
  useMaintenanceTimer('timeline');
  const chapters = useWorkspaceStore((state) => state.chapters);
  const timeline = useChapterPlanStore((state) => state.timeline);
  const [editing, setEditing] = useState<CodexTimeline | null>(null);

  // 按章号排列：后端已把已有章节的行同步成当前章序，预埋行保留写作时的章号。
  const ordered = [...timeline].sort((a, b) => a.chapterNo - b.chapterNo);

  if (ordered.length === 0) {
    return (
      <Text type="supporting" color="secondary">
        还没有时间线记录。章节定稿后会自动抽取故事内时间、事件与不可逆变化。
      </Text>
    );
  }

  return (
    <>
      <Stack className="codex-grid" direction="horizontal" gap={2}>
        {ordered.map((row) => {
          const chapter = row.chapterId
            ? chapters.find((item) => item.id === row.chapterId)
            : undefined;
          const rowLabel = chapter
            ? `第 ${chapter.orderIndex + 1} 章 · ${chapter.title}`
            : `第 ${row.chapterNo} 章 · 预埋`;
          const events = (() => {
            try {
              return JSON.parse(row.events) as string[];
            } catch {
              return [];
            }
          })();
          return (
            <Stack
              key={row.chapterId ?? `planted-${row.chapterNo}`}
              className="codex-card codex-grid-card"
              direction="vertical"
              gap={1}
              onClick={() => setEditing(row)}
              style={
                {
                  '--card-tone': 'rgba(var(--semi-blue-0), 1)',
                  '--card-tone-deep': 'rgba(var(--semi-blue-8), 1)',
                } as CSSProperties
              }>
              <Stack direction="horizontal" gap={1} vAlign="center" hAlign="between">
                <ToneBadge color="blue" label={`第 ${chapter ? chapter.orderIndex + 1 : row.chapterNo} 章`} />
                <Text type="supporting" color="secondary" className="codex-card-title">
                  {chapter ? chapter.title : '预埋'}
                </Text>
              </Stack>
              <Text type="supporting" color="secondary">
                {row.storyTime || '（未填故事内时间）'}
              </Text>
              <Text type="body" className="codex-card-preview">
                {events.join('、') || '（未填事件）'}
              </Text>
              {row.outcome ? (
                <Text type="supporting" color="secondary" className="codex-card-preview">
                  不可逆：{row.outcome}
                </Text>
              ) : null}
            </Stack>
          );
        })}
      </Stack>

      {/* 编辑弹窗：点击卡片打开。 */}
      <Dialog
        isOpen={editing !== null}
        onOpenChange={(open) => !open && setEditing(null)}
        width={480}
        padding={4}
        purpose="form">
        {editing ? (
          <TimelineEditDialog
            row={editing}
            rowLabel={
              editing.chapterId
                ? `第 ${
                    chapters.find((item) => item.id === editing.chapterId)?.orderIndex + 1
                  } 章`
                : `第 ${editing.chapterNo} 章 · 预埋`
            }
            onClose={() => setEditing(null)}
          />
        ) : null}
      </Dialog>
    </>
  );
}
