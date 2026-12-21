import { useState } from 'react';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { Stack } from '@astryxdesign/core/Layout';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import {
  SegmentedControl,
  SegmentedControlItem,
} from '@astryxdesign/core/SegmentedControl';
import { errorMessage } from '../api/client';
import type { Chapter } from '../api/types';

const STATUS_LABEL: Record<string, string> = {
  draft: '草稿',
  revise: '修订',
  final: '定稿',
};

export function ChapterDialog({
  chapter,
  wordCount,
  onClose,
  onSave,
}: {
  chapter: Chapter;
  wordCount: number;
  onClose: () => void;
  onSave: (input: { title?: string; status?: string }) => Promise<void>;
}) {
  const [title, setTitle] = useState(chapter.title);
  const [status, setStatus] = useState(chapter.status);
  const [isSaving, setIsSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = async () => {
    if (!title.trim()) {
      setError('章节标题不能为空');
      return;
    }
    setIsSaving(true);
    try {
      await onSave({ title: title.trim(), status });
      onClose();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setIsSaving(false);
    }
  };

  return (
    <Dialog
      isOpen
      onOpenChange={(open) => !open && onClose()}
      width={460}
      padding={4}
      purpose="form">
      <Stack direction="vertical" gap={3}>
        <DialogHeader
          title={`第 ${chapter.orderIndex + 1} 章 · ${chapter.title}`}
          subtitle={`${wordCount} 字 · 状态：${STATUS_LABEL[chapter.status] ?? chapter.status}`}
          onOpenChange={(open) => !open && onClose()}
          hasDivider
        />
        <TextInput
          label="章节标题"
          value={title}
          onChange={setTitle}
          isRequired
          hasAutoFocus
        />
        <Stack direction="vertical" gap={1}>
          <Text type="label">状态</Text>
          <SegmentedControl
            label="章节状态"
            value={status}
            onChange={setStatus}
            layout="fill">
            <SegmentedControlItem label="草稿" value="draft" />
            <SegmentedControlItem label="修订" value="revise" />
            <SegmentedControlItem label="定稿" value="final" />
          </SegmentedControl>
        </Stack>
        <Text type="supporting" color="secondary">
          改状态与标题会立即保存到本地数据库；正文仍按 800ms 防抖自动保存。
        </Text>
        {error ? (
          <Text type="supporting" color="primary">
            {error}
          </Text>
        ) : null}
        <Stack direction="horizontal" gap={2} hAlign="end">
          <Button label="取消" variant="ghost" onClick={onClose} />
          <Button
            label="保存"
            variant="primary"
            isLoading={isSaving}
            onClick={() => void submit()}
          />
        </Stack>
      </Stack>
    </Dialog>
  );
}
