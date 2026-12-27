import { useEffect, useState } from 'react';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { Stack } from '@astryxdesign/core/Layout';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { errorMessage } from '../api/client';
import type { Book, BookInput } from '../api/types';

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
      // eslint-disable-next-line react/set-state-in-effect -- 弹窗打开时重置表单是既定行为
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

export function EditBookDialog({
  book,
  onClose,
  onSubmit,
}: {
  book: Book;
  onClose: () => void;
  onSubmit: (id: string, input: BookInput) => Promise<void>;
}) {
  const [title, setTitle] = useState(book.title);
  const [subtitle, setSubtitle] = useState(book.subtitle ?? '');
  const [synopsis, setSynopsis] = useState(book.synopsis ?? '');
  const [isSaving, setIsSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  /* 换目标书时重填表单（对话框按 id 挂载，通常整轮卸载，这里兜底）。 */
  useEffect(() => {
    // eslint-disable-next-line react/set-state-in-effect -- 换书重填表单是既定行为
    setTitle(book.title);
    setSubtitle(book.subtitle ?? '');
    setSynopsis(book.synopsis ?? '');
    setError(null);
  }, [book.id, book.title, book.subtitle, book.synopsis]);

  const handleSubmit = async () => {
    if (!title.trim()) {
      setError('书名不能为空');
      return;
    }
    setIsSaving(true);
    try {
      await onSubmit(book.id, {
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
      isOpen
      onOpenChange={(open) => !open && onClose()}
      width={480}
      padding={4}
      purpose="form">
      <Stack direction="vertical" gap={3}>
        <DialogHeader
          title="编辑书籍"
          subtitle="改书名不影响章节与设定集。"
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
          placeholder="写给自己的那句话"
        />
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
            onClick={() => void handleSubmit()}
          />
        </Stack>
      </Stack>
    </Dialog>
  );
}

export function DeleteBookDialog({
  book,
  onClose,
  onSubmit,
}: {
  book: Book;
  onClose: () => void;
  onSubmit: (id: string) => Promise<void>;
}) {
  const [isSaving, setIsSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const handleSubmit = async () => {
    setIsSaving(true);
    try {
      await onSubmit(book.id);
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
      width={420}
      padding={4}
      purpose="form">
      <Stack direction="vertical" gap={3}>
        <DialogHeader
          title={`删除《${book.title}》`}
          subtitle={`${book.chapterCount} 章正文与全部设定集会一并删除，此操作无法撤销。`}
          onOpenChange={(open) => !open && onClose()}
          hasDivider
        />
        {error ? (
          <Text type="supporting" color="primary">
            {error}
          </Text>
        ) : null}
        <Stack direction="horizontal" gap={2} hAlign="end">
          <Button label="取消" variant="ghost" onClick={onClose} />
          <Button
            label="确认删除"
            variant="destructive"
            isLoading={isSaving}
            onClick={() => void handleSubmit()}
          />
        </Stack>
      </Stack>
    </Dialog>
  );
}
