import { useEffect, useState } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Card } from '@astryxdesign/core/Card';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { Icon } from '@astryxdesign/core/Icon';
import { List, ListItem } from '@astryxdesign/core/List';
import {
  BookOpenIcon,
  ChatBubbleLeftRightIcon,
  CheckIcon,
  LightBulbIcon,
  LinkIcon,
  PlusIcon,
  SparklesIcon,
  TrashIcon,
  XMarkIcon,
} from '@heroicons/react/24/outline';
import {
  selectSelectedBook,
  useWorkspaceStore,
} from '../stores/workspaceStore';
import { HeaderDivider } from '../components/HeaderDivider';
import { countWords, useEditorStore } from '../stores/editorStore';
import { draftLabel, useDraftStore } from '../stores/draftStore';
import { useUiStore } from '../stores/uiStore';
import { errorMessage } from '../api/client';
import { api } from '../api/client';
import type { Draft } from '../api/types';
import { useToast } from '@astryxdesign/core/Toast';

/** 草稿列表项：删除两步确认——先点垃圾桶进入确认态，勾=确认删，叉=取消（防误触）。 */
function DraftListItem({
  draft,
  isActive,
  onSelect,
  onDelete,
}: {
  draft: Draft;
  isActive: boolean;
  onSelect: () => void;
  onDelete: () => void;
}) {
  const [confirming, setConfirming] = useState(false);
  const wordCount = countWords(draft.content);
  return (
    <ListItem
      itemKey={draft.id}
      isSelected={isActive}
      label={draftLabel(draft.title)}
      endContent={
        confirming ? (
          <Stack direction="horizontal" gap={0.5} vAlign="center">
            <Button
              label="确认删除"
              isIconOnly
              size="sm"
              variant="primary"
              tooltip="确认删除这份草稿"
              icon={<Icon icon={CheckIcon} size="xsm" color="inherit" />}
              onClick={(event) => {
                event.stopPropagation();
                setConfirming(false);
                onDelete();
              }}
            />
            <Button
              label="取消删除"
              isIconOnly
              size="sm"
              variant="ghost"
              tooltip="取消，保留草稿"
              icon={<Icon icon={XMarkIcon} size="xsm" color="inherit" />}
              onClick={(event) => {
                event.stopPropagation();
                setConfirming(false);
              }}
            />
          </Stack>
        ) : (
          <Stack direction="horizontal" gap={1} vAlign="center">
            <Text type="supporting" color="secondary">
              {wordCount > 0 ? `${wordCount} 字` : '空'}
            </Text>
            <Button
              label="删除草稿"
              isIconOnly
              size="sm"
              variant="ghost"
              tooltip="删除这份草稿"
              icon={<Icon icon={TrashIcon} size="xsm" color="error" />}
              onClick={(event) => {
                event.stopPropagation();
                setConfirming(true);
              }}
            />
          </Stack>
        )
      }
      onClick={onSelect}
    />
  );
}

/** 草稿标题：静态时长得像标题文字，点击变输入框，失焦/回车保存（Esc 取消）。
    标题是独立字段，不再自动用正文首行充当（ADR 0006）。 */
function DraftTitleInput({
  title,
  onCommit,
}: {
  title: string;
  onCommit: (title: string) => void;
}) {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(title);

  if (!editing) {
    return (
      <button
        type="button"
        className="draft-title"
        aria-label="草稿标题，点击编辑"
        onClick={() => {
          setDraft(title);
          setEditing(true);
        }}>
        {draftLabel(title)}
      </button>
    );
  }
  return (
    <input
      className="draft-title-input"
      autoFocus
      value={draft}
      placeholder="未命名草稿"
      aria-label="草稿标题"
      onChange={(event) => setDraft(event.target.value)}
      onBlur={() => {
        setEditing(false);
        const next = draft.trim();
        if (next !== title.trim()) onCommit(next);
      }}
      onKeyDown={(event) => {
        if (event.key === 'Enter') event.currentTarget.blur();
        if (event.key === 'Escape') {
          setDraft(title);
          setEditing(false);
        }
      }}
    />
  );
}

/** 草稿页主体：左侧草稿列表，右侧编辑区（ADR 0006）。
    编辑区右上「在对话中引用」把草稿登记为引用，随作者下一条消息进上下文；
    「和 Agent 讨论」直接发起一轮纯草稿讨论。 */
function DraftBody() {
  const showToast = useToast();
  const book = useWorkspaceStore(selectSelectedBook);
  const drafts = useDraftStore((state) => state.drafts);
  const activeDraftId = useDraftStore((state) => state.activeDraftId);
  const content = useDraftStore((state) => state.content);
  const saveState = useDraftStore((state) => state.saveState);
  const savedAt = useDraftStore((state) => state.savedAt);
  const update = useDraftStore((state) => state.update);
  const selectDraft = useDraftStore((state) => state.selectDraft);
  const removeDraft = useDraftStore((state) => state.removeDraft);
  const rename = useDraftStore((state) => state.rename);
  const quoteDraft = useEditorStore((state) => state.quoteDraft);
  const requestDraftDiscuss = useUiStore((state) => state.requestDraftDiscuss);
  /* 草稿提取是一次阻塞的 LLM 调用：按钮置灰防止连点。 */
  const [extracting, setExtracting] = useState(false);

  const active = drafts.find((draft) => draft.id === activeDraftId) ?? null;
  const wordCount = countWords(content);
  /* 编辑区只在 active 存在时渲染，这里提前算好标题给发送侧动作复用。 */
  const displayTitle = active ? draftLabel(active.title) : '未命名草稿';

  const saveLabel =
    saveState === 'saving'
      ? '保存中…'
      : saveState === 'error'
        ? '保存失败'
        : savedAt
          ? `已保存 ${savedAt}`
          : '已保存';

  /* 发送侧动作都以当前草稿全文为快照；空草稿直接提示，不产生空引用。 */
  const withDraftText = (run: (title: string, text: string) => void) => {
    const text = content.trim();
    if (!text) {
      showToast({ body: '草稿还是空的，先写点想法', type: 'error', uniqueID: 'draft-page' });
      return;
    }
    run(displayTitle, text);
  };

  return (
    <Stack className="draft-layout" direction="horizontal" gap={2}>
      <Stack className="draft-side" direction="vertical" gap={1}>
        <Stack className="side-section-head" direction="horizontal" hAlign="between" vAlign="center">
          <Text type="label" color="secondary">
            草稿 · {drafts.length}
          </Text>
        </Stack>
        {drafts.length === 0 ? (
          <Stack className="draft-side-empty" direction="vertical" gap={1} vAlign="center">
            <Text type="supporting" color="secondary">
              还没有草稿。
              <br />
              新建一份，把想法、提纲或要跟 AI
              讨论的问题写在这里——不会动到正文。
            </Text>
          </Stack>
        ) : (
          <List density="compact" edge="outset">
            {drafts.map((draft) => (
              <DraftListItem
                key={draft.id}
                draft={draft}
                isActive={draft.id === activeDraftId}
                onSelect={() => selectDraft(draft.id)}
                onDelete={() => {
                  void removeDraft(draft.id).catch((err: unknown) =>
                    showToast({ body: errorMessage(err), type: 'error', uniqueID: 'draft-page' }),
                  );
                }}
              />
            ))}
          </List>
        )}
      </Stack>

      {active ? (
        <Stack className="draft-main" direction="vertical">
          <Stack className="draft-editor-head" direction="horizontal" gap={1.5} vAlign="center">
            <DraftTitleInput
              title={active.title}
              onCommit={(next) => {
                void rename(next).catch((err: unknown) =>
                  showToast({ body: errorMessage(err), type: 'error', uniqueID: 'draft-page' }),
                );
              }}
            />
            <Stack className="spacer" />
            <Text type="supporting" color="secondary">
              {saveLabel} · {wordCount} 字
            </Text>
            <HeaderDivider />
            <Button
              label="在对话中引用"
              isIconOnly
              size="sm"
              variant="ghost"
              tooltip="把草稿挂到对话输入框，随你下一条消息一起发给 AI"
              icon={<Icon icon={LinkIcon} size="xsm" color="inherit" />}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() =>
                withDraftText((title, text) => {
                  quoteDraft({ id: active.id, title, text });
                  showToast({
                    body: '草稿已挂到对话输入框，输入想法后一起发送',
                    type: 'info',
                    uniqueID: 'draft-page',
                  });
                })
              }
            />
            <Button
              label="和 Agent 讨论"
              isIconOnly
              size="sm"
              variant="ghost"
              tooltip="直接把这份草稿发给 AI，围绕它讨论"
              icon={<Icon icon={ChatBubbleLeftRightIcon} size="xsm" color="inherit" />}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() =>
                withDraftText((title, text) => {
                  requestDraftDiscuss({ draftId: active.id, title, text });
                  showToast({
                    body: '已把草稿发给 Agent，看右侧对话',
                    type: 'info',
                    uniqueID: 'draft-page',
                  });
                })
              }
            />
            <Button
              label="从这份草稿提取设定"
              isIconOnly
              size="sm"
              variant="ghost"
              isDisabled={extracting}
              tooltip="把这份草稿里的设定拆成提案收进设定集"
              icon={<Icon icon={SparklesIcon} size="xsm" color="inherit" />}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => {
                if (!book) return;
                // 后端按库里的草稿正文提取：先落盘当前编辑内容再调用。
                void useDraftStore
                  .getState()
                  .flush()
                  .then(() => {
                    setExtracting(true);
                    return api.extractCodexDraft(book.id, active.id);
                  })
                  .then((result) => {
                    const count = result.pending.length + result.posted;
                    showToast({
                      body: count
                        ? count === result.pending.length && count > 0
                          ? `从草稿提出 ${count} 条设定提案，全部待确认`
                          : `从草稿提出设定：${result.posted} 条已入账，${result.pending.length} 条待确认`
                        : '这份草稿没有提取到值得记录的新设定',
                      type: 'info',
                      uniqueID: 'draft-page',
                    });
                  })
                  .catch((err: unknown) => {
                    showToast({ body: errorMessage(err), type: 'error', uniqueID: 'draft-page' });
                  })
                  .finally(() => setExtracting(false));
              }}
            />
          </Stack>
          <textarea
            className="prose-input prose-input--draft"
            aria-label="讨论草稿"
            value={content}
            placeholder="想法、提纲、要和 AI 讨论的问题都写在这里。自动保存，不会动到正文；要进对话就点右上角「在对话中引用」或「和 Agent 讨论」。"
            onChange={(event) => update(event.target.value)}
            onBlur={() => void useDraftStore.getState().flush()}
          />
        </Stack>
      ) : (
        <Stack className="draft-side-empty draft-main" direction="vertical" gap={1} vAlign="center">
          <Text type="supporting" color="secondary">
            {book
              ? '选中左侧一份草稿开始编辑，或新建一份。'
              : '先选一本书。'}
          </Text>
        </Stack>
      )}
    </Stack>
  );
}

/** 草稿页：书级讨论草稿，从导航轨进入，与工作台分离。 */
export function DraftsPage() {
  const book = useWorkspaceStore(selectSelectedBook);
  const openDrafts = useDraftStore((state) => state.open);
  const createDraft = useDraftStore((state) => state.createDraft);

  /* 草稿数据跟随选中的书加载；切书时 store 内部先 flush 旧草稿再拉新列表。 */
  useEffect(() => {
    void openDrafts(book?.id ?? null);
  }, [book?.id, openDrafts]);

  return (
    <Stack className="page-root drafts-page" direction="horizontal">
      <Card className="stage-card" padding={0} elevation="low">
        <Stack className="stage-body" direction="vertical">
          <Stack className="ws-header" direction="horizontal" gap={1.5} vAlign="center">
            <Icon icon={LightBulbIcon} size="xsm" color="secondary" />
            <Text type="supporting" color="secondary">
              {book ? `《${book.title}》` : '还没有选中的书'}
            </Text>
            <Text type="supporting" color="secondary">
              丨
            </Text>
            <Text type="supporting" color="secondary">
              想法与提纲，随时和 AI 讨论；不会动到正文
            </Text>
            <Stack className="spacer" />
            {book ? (
              <Button
                label="新建草稿"
                isIconOnly
                size="sm"
                variant="ghost"
                tooltip="新建一份讨论草稿"
                icon={<Icon icon={PlusIcon} size="xsm" color="inherit" />}
                onClick={() => void createDraft()}
              />
            ) : null}
          </Stack>
          {book ? (
            <Stack className="drafts-body" direction="vertical">
              <DraftBody />
            </Stack>
          ) : (
            <Stack className="stage-body" hAlign="center" vAlign="center">
              <Stack className="empty-card" direction="vertical" gap={2} hAlign="center">
                <Icon icon={BookOpenIcon} size="md" color="secondary" />
                <h3>还没有选中的书</h3>
                <Text type="supporting" color="secondary">
                  从顶栏「选书」里挑一本，草稿会跟着书走。
                </Text>
              </Stack>
            </Stack>
          )}
        </Stack>
      </Card>
    </Stack>
  );
}
