import { useEffect, useState } from 'react';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { Stack } from '@astryxdesign/core/Layout';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { errorMessage } from '../api/client';
import type { BookInput } from '../api/types';

export function NewBookDialog({
  isOpen,
  onClose,
  onSubmit,
}: {
  isOpen: boolean;
  onClose: () => void;
  onSubmit: (input: BookInput) => Promise<void>;
}) {
  const [title, setTitle] = useState('');
  const [subtitle, setSubtitle] = useState('');
  const [synopsis, setSynopsis] = useState('');
  const [isSaving, setIsSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (isOpen) {
      setTitle('');
      setSubtitle('');
      setSynopsis('');
      setError(null);
    }
  }, [isOpen]);

  const handleSubmit = async () => {
    if (!title.trim()) {
      setError('书名不能为空');
      return;
    }
    setIsSaving(true);
    try {
      await onSubmit({
        title: title.trim(),
        subtitle: subtitle.trim() || null,
        synopsis: synopsis.trim() || null,
      });
      onClose();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setIsSaving(false);
    }
  };

  return (
    <Dialog
      isOpen={isOpen}
      onOpenChange={(open) => !open && onClose()}
      width={480}
      padding={4}
      purpose="form">
      <Stack direction="vertical" gap={3}>
        <DialogHeader
          title="创建新书"
          subtitle="书名必填；创建后直接进工作台，第 1 章是空的。"
          onOpenChange={(open) => !open && onClose()}
          hasDivider
        />
        <TextInput
          label="书名"
          value={title}
          onChange={setTitle}
          isRequired
          hasAutoFocus
          placeholder="例如：长夜将明"
        />
        <TextInput
          label="副标题"
          value={subtitle}
          onChange={setSubtitle}
          isOptional
          placeholder="可留空"
        />
        <TextInput
          label="一句话简介"
          value={synopsis}
          onChange={setSynopsis}
          isOptional
          placeholder="写给自己的那句话，后面可以改"
        />
        {error ? (
          <Text type="supporting" color="primary">
            {error}
          </Text>
        ) : null}
        <Stack direction="horizontal" gap={2} hAlign="end">
          <Button label="取消" variant="ghost" onClick={onClose} />
          <Button
            label="创建并开始写"
            variant="primary"
            isLoading={isSaving}
            onClick={() => void handleSubmit()}
          />
        </Stack>
      </Stack>
    </Dialog>
  );
}
