/** 文风页签（并入设定集，ADR 0006 同期整理）：文风档案（禁用词、必守写法、人物口吻）+ 样章。 */
import { useEffect, useState } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { Icon } from '@astryxdesign/core/Icon';
import { TextInput } from '@astryxdesign/core/TextInput';
import { TextArea } from '@astryxdesign/core/TextArea';
import { Selector } from '@astryxdesign/core/Selector';
import { Divider } from '@astryxdesign/core/Divider';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { Token } from '@astryxdesign/core/Token';
import {
  SegmentedControl,
  SegmentedControlItem,
} from '@astryxdesign/core/SegmentedControl';
import { PlusIcon, TrashIcon, XMarkIcon, CheckIcon } from '@heroicons/react/24/outline';
import { LedgerToggle } from '../LedgerToggle';
import { useToast } from '@astryxdesign/core/Toast';
import { errorMessage } from '../../api/client';
import { useMaintenanceTimer } from '../../hooks/useMaintenanceTimer';
import {
  selectSelectedBook,
  selectSelectedChapter,
  useWorkspaceStore,
} from '../../stores/workspaceStore';
import { useEditorStore, countWords } from '../../stores/editorStore';
import { useCodexStore } from '../../stores/codexStore';
import { useStyleStore } from '../../stores/styleStore';
import type { CodexCharacterVoice, CodexStyleSample } from '../../api/types';

/** 样章上限与后端校验一致。 */
const MAX_SAMPLE_CHARS = 800;

/** 人物口吻弹窗载荷：index 为 null 表示新增。 */
type VoiceDraft = {
  index: number | null;
  entityId: string | null;
  style: string;
  catchphrase: string;
};

function sectionLabel(text: string, extra?: React.ReactNode) {
  return (
    <Stack className="side-section-head" direction="horizontal" hAlign="between" vAlign="center">
      <Text type="label" color="secondary">
        {text}
      </Text>
      {extra}
    </Stack>
  );
}

/** 字符数（与后端 char_len 同口径：去空白后计数）。 */
function sampleChars(text: string): number {
  return countWords(text);
}

export function StyleTab() {
  // 维护耗时埋点：文风分项。
  useMaintenanceTimer('style');
  const book = useWorkspaceStore(selectSelectedBook);
  const chapter = useWorkspaceStore(selectSelectedChapter);
  const selection = useEditorStore((state) => state.selection);
  const entities = useCodexStore((state) => state.entities);
  const loadEntities = useCodexStore((state) => state.loadBook);
  const profile = useStyleStore((state) => state.profile);
  const samples = useStyleStore((state) => state.samples);
  const legacyEntries = useStyleStore((state) => state.legacyEntries);
  const loadStyle = useStyleStore((state) => state.loadBook);
  const saveProfile = useStyleStore((state) => state.saveProfile);
  const saveSample = useStyleStore((state) => state.saveSample);
  const deleteSample = useStyleStore((state) => state.deleteSample);
  const deleteEntry = useCodexStore((state) => state.deleteEntry);
  const showToast = useToast();

  // 档案草稿：未保存前不落库；「保存档案」一次性提交。
  const [bannedInput, setBannedInput] = useState('');
  const [mustKeepInput, setMustKeepInput] = useState('');
  const [voices, setVoices] = useState<CodexCharacterVoice[]>([]);
  // 禁用词 / 必守写法的行内输入：点 + 才展开（同人物卡别名）。
  const [isAddingBanned, setIsAddingBanned] = useState(false);
  const [isAddingMustKeep, setIsAddingMustKeep] = useState(false);
  // 分页 chips：人物口吻 / 样章。
  const [section, setSection] = useState<'voices' | 'samples'>('samples');
  // 样章详情弹窗：只读，点击卡片非控件区域打开。
  const [viewingSample, setViewingSample] = useState<CodexStyleSample | null>(null);
  // 粘贴样章弹窗。
  const [isSampleDraft, setIsSampleDraft] = useState(false);
  // 人物口吻编辑弹窗：禁止内联表单，新增与编辑都在弹窗完成。
  const [voiceDraft, setVoiceDraft] = useState<VoiceDraft | null>(null);

  useEffect(() => {
    void loadStyle(book?.id ?? null);
    void loadEntities(book?.id ?? null);
  }, [book?.id, loadStyle, loadEntities]);

  // 档案载入后重置草稿。
  useEffect(() => {
    // eslint-disable-next-line react/set-state-in-effect -- 数据到达后重置表单是既定行为
    setVoices(profile?.characterVoice ?? []);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [profile?.updatedAt]);

  if (!book) return null;

  const report = (err: unknown) =>
    showToast({ body: errorMessage(err), type: 'error', uniqueID: 'style-page' });

  const bannedWords = profile?.bannedWords ?? [];
  const mustKeep = profile?.mustKeep ?? [];

  /** 档案里加一个词：输入去重后合并提交。 */
  const addToProfile = async (
    field: 'bannedWords' | 'mustKeep',
    current: string[],
    value: string,
    successText: string,
  ) => {
    const word = value.trim();
    if (!word) return;
    if (current.includes(word)) {
      showToast({ body: `「${word}」已经在列表里`, type: 'info', uniqueID: 'style-page' });
      return;
    }
    try {
      await saveProfile(book.id, { [field]: [...current, word] });
      showToast({ body: successText, type: 'info', uniqueID: 'style-page' });
    } catch (err) {
      report(err);
    }
  };

  const removeFromProfile = async (field: 'bannedWords' | 'mustKeep', current: string[], word: string) => {
    try {
      await saveProfile(book.id, {
        [field]: current.filter((item) => item !== word),
      });
    } catch (err) {
      report(err);
    }
  };

  const saveVoices = async (next: CodexCharacterVoice[]) => {
    try {
      await saveProfile(book.id, { characterVoice: next });
      showToast({ body: '人物口吻已保存', type: 'info', uniqueID: 'style-page' });
    } catch (err) {
      report(err);
    }
  };

  /** 口吻弹窗保存：更新数组对应项（或追加）后立即落库。 */
  const submitVoice = async () => {
    if (!voiceDraft) return;
    const item: CodexCharacterVoice = {
      entityId: voiceDraft.entityId,
      style: voiceDraft.style.trim(),
      catchphrase: voiceDraft.catchphrase.trim(),
    };
    const next =
      voiceDraft.index === null
        ? [...voices, item]
        : voices.map((existing, i) => (i === voiceDraft.index ? item : existing));
    setVoiceDraft(null);
    await saveVoices(next);
  };

  /** 存入样章：编辑器选区或粘贴；默认不启用，由开关打开。 */
  const addSample = async (text: string, active: boolean) => {
    const trimmed = text.trim();
    if (!trimmed) return;
    if (sampleChars(trimmed) > MAX_SAMPLE_CHARS) {
      showToast({
        body: `样章不能超过 ${MAX_SAMPLE_CHARS} 字（当前 ${sampleChars(trimmed)} 字）`,
        type: 'error',
        uniqueID: 'style-page',
      });
      return;
    }
    try {
      await saveSample(book.id, {
        text: trimmed,
        sourceChapterId: chapter?.id ?? null,
        active,
      });
      showToast({ body: '样章已存入', type: 'info', uniqueID: 'style-page' });
    } catch (err) {
      report(err);
    }
  };

  const toggleSample = async (sampleId: string, text: string, active: boolean) => {
    try {
      await saveSample(book.id, { id: sampleId, text, active });
    } catch (err) {
      report(err);
    }
  };

  const entityOptions = entities.map((entity) => ({ value: entity.id, label: entity.name }));

  return (
    <Stack direction="vertical" gap={3}>
      {/* 未迁移的文风条目：逐条处理后消失。 */}
      {legacyEntries.length > 0 ? (
        <Stack className="codex-card" direction="vertical" gap={1}>
          <Text type="label" color="secondary">
            未迁移的文风条目 · {legacyEntries.length}
          </Text>
          <Text type="supporting" color="secondary">
            旧版文风条目不再参与注入。逐条确认：并入下面的档案后删除，或直接删除。
          </Text>
          {legacyEntries.map((entry) => (
            <Stack key={entry.id} direction="horizontal" gap={1.5} vAlign="center" hAlign="between">
              <Text type="supporting" color="secondary">
                {entry.title}：{entry.content}
              </Text>
              <Stack direction="horizontal" gap={0.5}>
                <Button
                  label="并入禁用词"
                  size="sm"
                  variant="ghost"
                  onClick={() => {
                    void addToProfile(
                      'bannedWords',
                      bannedWords,
                      entry.title,
                      '已并入禁用词',
                    ).then(() => deleteEntry(entry.id));
                  }}
                />
                <Button
                  label="删除"
                  isIconOnly
                  size="sm"
                  variant="ghost"
                  tooltip="删除"
                  icon={<Icon icon={TrashIcon} size="xsm" color="error" />}
                  onClick={() => void deleteEntry(entry.id)}
                />
              </Stack>
            </Stack>
          ))}
        </Stack>
      ) : null}

      {/* 文风档案：禁用词、必守写法（Token 呈现，点 + 才展开输入框，同人物卡别名）。 */}
      <Text type="label" color="secondary">
        文风档案
      </Text>
      {sectionLabel(`禁用词 · ${bannedWords.length}`)}
      <Stack className="codex-alias-row" direction="horizontal" gap={1} vAlign="center">
        {bannedWords.map((word) => (
          <Token
            key={word}
            label={word}
            size="sm"
            onRemove={() => void removeFromProfile('bannedWords', bannedWords, word)}
          />
        ))}
        {isAddingBanned ? (
          <>
            <TextInput
              label="新增禁用词"
              isLabelHidden
              size="sm"
              value={bannedInput}
              onChange={setBannedInput}
              placeholder="回车确认"
              hasAutoFocus
              width={160}
              onEnter={() => {
                void addToProfile('bannedWords', bannedWords, bannedInput, '已添加禁用词');
                setBannedInput('');
                setIsAddingBanned(false);
              }}
            />
            <Button
              label="取消添加禁用词"
              isIconOnly
              size="sm"
              variant="ghost"
              tooltip="取消添加"
              icon={<Icon icon={XMarkIcon} size="xsm" color="inherit" />}
              onClick={() => {
                setBannedInput('');
                setIsAddingBanned(false);
              }}
            />
          </>
        ) : (
          <>
            {bannedWords.length === 0 ? (
              <Text type="supporting" color="secondary">
                不许出现的词，保存后注入续写提示。
              </Text>
            ) : null}
            <Button
              label="添加禁用词"
              isIconOnly
              size="sm"
              variant="ghost"
              tooltip="添加禁用词"
              icon={<Icon icon={PlusIcon} size="xsm" color="inherit" />}
              onClick={() => setIsAddingBanned(true)}
            />
          </>
        )}
      </Stack>

      {sectionLabel(`必须保持的写法 · ${mustKeep.length}`)}
      <Stack className="codex-alias-row" direction="horizontal" gap={1} vAlign="center">
        {mustKeep.map((word) => (
          <Token
            key={word}
            label={word}
            size="sm"
            onRemove={() => void removeFromProfile('mustKeep', mustKeep, word)}
          />
        ))}
        {isAddingMustKeep ? (
          <>
            <TextInput
              label="新增必守写法"
              isLabelHidden
              size="sm"
              value={mustKeepInput}
              onChange={setMustKeepInput}
              placeholder="回车确认"
              hasAutoFocus
              width={160}
              onEnter={() => {
                void addToProfile('mustKeep', mustKeep, mustKeepInput, '已添加必守写法');
                setMustKeepInput('');
                setIsAddingMustKeep(false);
              }}
            />
            <Button
              label="取消添加必守写法"
              isIconOnly
              size="sm"
              variant="ghost"
              tooltip="取消添加"
              icon={<Icon icon={XMarkIcon} size="xsm" color="inherit" />}
              onClick={() => {
                setMustKeepInput('');
                setIsAddingMustKeep(false);
              }}
            />
          </>
        ) : (
          <>
            {mustKeep.length === 0 ? (
              <Text type="supporting" color="secondary">
                称谓、人名拼法等必须一致的写法。
              </Text>
            ) : null}
            <Button
              label="添加必守写法"
              isIconOnly
              size="sm"
              variant="ghost"
              tooltip="添加必守写法"
              icon={<Icon icon={PlusIcon} size="xsm" color="inherit" />}
              onClick={() => setIsAddingMustKeep(true)}
            />
          </>
        )}
      </Stack>

      {/* 档案区（Token 行）与分页卡片区的水平分隔。 */}
      <Divider orientation="horizontal" variant="subtle" />

      {/* 分页 chips：人物口吻 / 样章；右侧 + 按分页新增（都在弹窗完成）。 */}
      <Stack direction="horizontal" gap={1} vAlign="center" hAlign="between">
        <SegmentedControl
          size="sm"
          value={section}
          onChange={(value) => setSection(value as typeof section)}
          label="文风分页">
          <SegmentedControlItem value="samples" label={`样章 · ${samples.length}`} />
          <SegmentedControlItem value="voices" label={`人物口吻 · ${voices.length}`} />
        </SegmentedControl>
        <Button
          label="新增"
          isIconOnly
          size="sm"
          variant="ghost"
          tooltip={section === 'voices' ? '添加人物口吻' : '粘贴样章'}
          icon={<Icon icon={PlusIcon} size="xsm" color="inherit" />}
          onClick={() => {
            if (section === 'voices') {
              setVoiceDraft({ index: null, entityId: null, style: '', catchphrase: '' });
            } else {
              setIsSampleDraft(true);
            }
          }}
        />
      </Stack>

      {/* 人物口吻：grid 只读卡片，点卡片进编辑弹窗。 */}
      {section === 'voices' ? (
        voices.length === 0 ? (
          <Text type="supporting" color="secondary">
            按人物写说话方式和口头禅；只注入本章出场人物的口吻。
          </Text>
        ) : (
          <Stack className="codex-grid" direction="horizontal" gap={2}>
            {voices.map((voice, index) => (
              <Stack
                key={index}
                className="codex-card codex-grid-card"
                direction="vertical"
                gap={1}
                onClick={() =>
                  setVoiceDraft({
                    index,
                    entityId: voice.entityId ?? null,
                    style: voice.style,
                    catchphrase: voice.catchphrase,
                  })
                }>
                <Stack direction="horizontal" gap={1} vAlign="center" hAlign="between">
                  <Text type="body" weight="medium" className="codex-card-title">
                    {entities.find((entity) => entity.id === voice.entityId)?.name ?? '未指定人物'}
                  </Text>
                  <Button
                    label="删除口吻"
                    isIconOnly
                    size="sm"
                    variant="ghost"
                    tooltip="删除口吻"
                    icon={<Icon icon={TrashIcon} size="xsm" color="error" />}
                    onClick={(event) => {
                      event.stopPropagation();
                      setVoices((current) => current.filter((_, i) => i !== index));
                      void saveVoices(voices.filter((_, i) => i !== index));
                    }}
                  />
                </Stack>
                {voice.style ? (
                  <Text type="supporting" color="secondary" className="codex-card-preview">
                    说话方式：{voice.style}
                  </Text>
                ) : null}
                {voice.catchphrase ? (
                  <Text type="supporting" color="secondary" className="codex-card-preview">
                    口头禅：{voice.catchphrase}
                  </Text>
                ) : null}
              </Stack>
            ))}
          </Stack>
        )
      ) : samples.length === 0 ? (
        <Text type="supporting" color="secondary">
          还没有样章。点右上角「+」粘贴一段（{MAX_SAMPLE_CHARS} 字内），或回工作台选中正文后点「存为样章」。
        </Text>
      ) : (
        <Stack className="codex-grid" direction="horizontal" gap={2}>
          {samples.map((sample) => (
            <Stack
              key={sample.id}
              className="codex-card codex-grid-card"
              direction="vertical"
              gap={1}
              onClick={() => setViewingSample(sample)}>
              <Text type="supporting" color="secondary">
                {sampleChars(sample.text)} 字
                {sample.sourceChapterId ? ' · 来自编辑器' : ' · 粘贴'}
              </Text>
              <Text type="body" className="codex-card-preview">
                {sample.text}
              </Text>
              {/* 底栏拦截点击冒泡：开关与删除不触发卡片的详情弹窗。 */}
              <Stack
                className="codex-card-foot"
                direction="horizontal"
                gap={1}
                vAlign="center"
                hAlign="between"
                onClick={(event) => event.stopPropagation()}>
                <LedgerToggle
                  isOn={sample.active}
                  onLabel="已启用"
                  offLabel="启用"
                  icon={<Icon icon={CheckIcon} size="xsm" color="inherit" />}
                  onToggle={() => void toggleSample(sample.id, sample.text, !sample.active)}
                />
                <Button
                  label="删除样章"
                  isIconOnly
                  size="sm"
                  variant="ghost"
                  tooltip="删除样章"
                  icon={<Icon icon={TrashIcon} size="xsm" color="error" />}
                  onClick={() => void deleteSample(sample.id)}
                />
              </Stack>
            </Stack>
          ))}
        </Stack>
      )}

      {/* 样章详情弹窗：只读全文，卡片里是三行截断预览。 */}
      <Dialog
        isOpen={viewingSample !== null}
        onOpenChange={(open) => !open && setViewingSample(null)}
        width={520}
        padding={4}
        purpose="info">
        {viewingSample ? (
          <Stack direction="vertical" gap={3}>
            <DialogHeader
              title={`样章 · ${sampleChars(viewingSample.text)} 字`}
              subtitle={viewingSample.sourceChapterId ? '来自编辑器' : '粘贴'}
              onOpenChange={(open) => !open && setViewingSample(null)}
              hasDivider
            />
            <Text type="supporting" color="secondary">
              {viewingSample.active ? '已启用：本段样章注入续写提示的「文风」段' : '未启用'}
            </Text>
            <Text type="body" className="pre-wrap-text">
              {viewingSample.text}
            </Text>
          </Stack>
        ) : null}
      </Dialog>

      {/* 人物口吻弹窗：新增与编辑共用。 */}
      <Dialog
        isOpen={voiceDraft !== null}
        onOpenChange={(open) => !open && setVoiceDraft(null)}
        width={440}
        padding={4}
        purpose="form">
        {voiceDraft ? (
          <Stack direction="vertical" gap={3}>
            <DialogHeader
              title={voiceDraft.index === null ? '新增人物口吻' : '编辑人物口吻'}
              onOpenChange={(open) => !open && setVoiceDraft(null)}
              hasDivider
            />
            <Selector
              label="人物"
              hasClear
              options={entityOptions}
              value={voiceDraft.entityId}
              onChange={(value) =>
                setVoiceDraft((draft) => (draft ? { ...draft, entityId: value } : draft))
              }
            />
            <TextInput
              label="说话方式"
              value={voiceDraft.style}
              onChange={(style) =>
                setVoiceDraft((draft) => (draft ? { ...draft, style } : draft))
              }
              placeholder="说话方式，如：说话简短"
            />
            <TextInput
              label="口头禅"
              value={voiceDraft.catchphrase}
              onChange={(catchphrase) =>
                setVoiceDraft((draft) => (draft ? { ...draft, catchphrase } : draft))
              }
              placeholder="口头禅"
            />
            <Stack direction="horizontal" gap={2} hAlign="end">
              <Button label="取消" size="sm" onClick={() => setVoiceDraft(null)} />
              <Button label="保存" size="sm" variant="primary" onClick={() => void submitVoice()} />
            </Stack>
          </Stack>
        ) : null}
      </Dialog>

      {/* 粘贴样章弹窗：禁止内联表单，粘贴与选区存入都在这里完成。 */}
      <Dialog
        isOpen={isSampleDraft}
        onOpenChange={(open) => !open && setIsSampleDraft(false)}
        width={440}
        padding={4}
        purpose="form">
        <SampleComposer
          hasSelection={selection.trim().length > 0}
          selectionChars={sampleChars(selection)}
          onClose={() => setIsSampleDraft(false)}
          onPaste={(text) => {
            void addSample(text, false);
            setIsSampleDraft(false);
          }}
          onSelection={() => {
            void addSample(selection, false);
            setIsSampleDraft(false);
          }}
        />
      </Dialog>
    </Stack>
  );
}

/** 粘贴样章弹窗内容：多行文本 + 「存为样章」；有编辑器选区时提供一键存入。 */
function SampleComposer({
  hasSelection,
  selectionChars,
  onClose,
  onPaste,
  onSelection,
}: {
  hasSelection: boolean;
  selectionChars: number;
  onClose: () => void;
  onPaste: (text: string) => void;
  onSelection: () => void;
}) {
  const [text, setText] = useState('');
  return (
    <Stack direction="vertical" gap={3}>
      <DialogHeader title="粘贴样章" onOpenChange={(open) => !open && onClose()} hasDivider />
      <TextArea
        label="粘贴样章"
        value={text}
        onChange={setText}
        rows={5}
        placeholder={`粘贴一段 ${MAX_SAMPLE_CHARS} 字内的样章…`}
      />
      <Stack direction="horizontal" gap={1.5} vAlign="center" hAlign="end">
        <Text type="supporting" color="secondary">
          {sampleChars(text)} 字
        </Text>
        <Button label="取消" size="sm" onClick={onClose} />
        <Button
          label="存为样章"
          size="sm"
          variant="primary"
          isDisabled={text.trim().length === 0}
          onClick={() => {
            onPaste(text);
            setText('');
          }}
        />
        {hasSelection ? (
          <Button
            label={`从编辑器选区存入（${selectionChars} 字）`}
            size="sm"
            onClick={onSelection}
          />
        ) : null}
      </Stack>
    </Stack>
  );
}
