/** 文风页：文风档案（禁用词、必守写法、人物口吻）+ 样章（一段，启用即注入）。 */
import { useEffect, useState } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Card } from '@astryxdesign/core/Card';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { Icon } from '@astryxdesign/core/Icon';
import { TextInput } from '@astryxdesign/core/TextInput';
import { TextArea } from '@astryxdesign/core/TextArea';
import { Selector } from '@astryxdesign/core/Selector';
import { Switch } from '@astryxdesign/core/Switch';
import { Token } from '@astryxdesign/core/Token';
import { BookOpenIcon, PlusIcon, TrashIcon } from '@heroicons/react/24/outline';
import { useToast } from '@astryxdesign/core/Toast';
import { errorMessage } from '../api/client';
import { useMaintenanceTimer } from '../hooks/useMaintenanceTimer';
import {
  selectSelectedBook,
  selectSelectedChapter,
  useWorkspaceStore,
} from '../stores/workspaceStore';
import { useEditorStore, countWords } from '../stores/editorStore';
import { useCodexStore } from '../stores/codexStore';
import { useStyleStore } from '../stores/styleStore';
import type { CodexCharacterVoice } from '../api/types';

/** 样章上限与后端校验一致。 */
const MAX_SAMPLE_CHARS = 300;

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

export function StylePage() {
  // 维护耗时埋点：文风页分项。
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

  useEffect(() => {
    void loadStyle(book?.id ?? null);
    void loadEntities(book?.id ?? null);
  }, [book?.id, loadStyle, loadEntities]);

  // 档案载入后重置草稿。
  useEffect(() => {
    setVoices(profile?.characterVoice ?? []);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [profile?.updatedAt]);

  if (!book) {
    return (
      <Stack className="page-root style-page" direction="horizontal">
        <Card className="stage-card" padding={0} elevation="low">
          <Stack className="stage-body" hAlign="center" vAlign="center">
            <Stack className="empty-card" direction="vertical" gap={2} hAlign="center">
              <Icon icon={BookOpenIcon} size="md" color="secondary" />
              <h3>还没有选中的书</h3>
              <Text type="supporting" color="secondary">
                从顶栏「选书」里挑一本，文风档案与样章跟着书走。
              </Text>
            </Stack>
          </Stack>
        </Card>
      </Stack>
    );
  }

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
    } catch (err) {
      report(err);
    }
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
    <Stack className="page-root style-page" direction="horizontal">
      <Card className="stage-card" padding={0} elevation="low">
        <Stack className="codex-main" direction="vertical">
          <Stack className="ws-header" direction="horizontal" gap={1.5} vAlign="center">
            <Text type="supporting" color="secondary">
              《{book.title}》
            </Text>
            <Text type="supporting" color="secondary">
              丨
            </Text>
            <Text type="supporting" color="secondary">
              文风
            </Text>
          </Stack>

          <Stack className="codex-detail codex-detail--flat" direction="vertical" gap={2}>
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
                        size="sm"
                        variant="ghost"
                        onClick={() => void deleteEntry(entry.id)}
                      />
                    </Stack>
                  </Stack>
                ))}
              </Stack>
            ) : null}

            {/* 文风档案：禁用词、必守写法、人物口吻。 */}
            <Text type="label" color="secondary">
              文风档案
            </Text>
            {sectionLabel(
              `禁用词 · ${bannedWords.length}`,
            )}
            <Stack className="codex-alias-row" direction="horizontal" gap={1} vAlign="center">
              {bannedWords.map((word) => (
                <Token
                  key={word}
                  label={word}
                  size="sm"
                  onRemove={() => void removeFromProfile('bannedWords', bannedWords, word)}
                />
              ))}
              {bannedWords.length === 0 ? (
                <Text type="supporting" color="secondary">
                  不许出现的词，保存后注入续写提示。
                </Text>
              ) : null}
            </Stack>
            <Stack direction="horizontal" gap={1} vAlign="center">
              <TextInput
                label="新增禁用词"
                isLabelHidden
                size="sm"
                value={bannedInput}
                onChange={setBannedInput}
                placeholder="输入禁用词，回车添加"
                onEnter={() => {
                  void addToProfile('bannedWords', bannedWords, bannedInput, '已添加禁用词');
                  setBannedInput('');
                }}
              />
              <Button
                label="添加禁用词"
                isIconOnly
                size="sm"
                variant="ghost"
                tooltip="添加禁用词"
                icon={<Icon icon={PlusIcon} size="xsm" color="inherit" />}
                onClick={() => {
                  void addToProfile('bannedWords', bannedWords, bannedInput, '已添加禁用词');
                  setBannedInput('');
                }}
              />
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
              {mustKeep.length === 0 ? (
                <Text type="supporting" color="secondary">
                  称谓、人名拼法等必须一致的写法。
                </Text>
              ) : null}
            </Stack>
            <Stack direction="horizontal" gap={1} vAlign="center">
              <TextInput
                label="新增必守写法"
                isLabelHidden
                size="sm"
                value={mustKeepInput}
                onChange={setMustKeepInput}
                placeholder="输入必须保持的写法，回车添加"
                onEnter={() => {
                  void addToProfile('mustKeep', mustKeep, mustKeepInput, '已添加必守写法');
                  setMustKeepInput('');
                }}
              />
              <Button
                label="添加必守写法"
                isIconOnly
                size="sm"
                variant="ghost"
                tooltip="添加必守写法"
                icon={<Icon icon={PlusIcon} size="xsm" color="inherit" />}
                onClick={() => {
                  void addToProfile('mustKeep', mustKeep, mustKeepInput, '已添加必守写法');
                  setMustKeepInput('');
                }}
              />
            </Stack>

            {sectionLabel(
              `人物口吻 · ${voices.length}`,
              <Button
                label="添加口吻"
                isIconOnly
                size="sm"
                variant="ghost"
                tooltip="添加人物口吻"
                icon={<Icon icon={PlusIcon} size="xsm" color="inherit" />}
                onClick={() =>
                  setVoices((current) => [...current, { entityId: null, style: '', catchphrase: '' }])
                }
              />,
            )}
            {voices.length === 0 ? (
              <Text type="supporting" color="secondary">
                按人物写说话方式和口头禅；只注入本章出场人物的口吻。
              </Text>
            ) : (
              voices.map((voice, index) => (
                <Stack key={index} className="codex-card ledger-row" direction="vertical" gap={1}>
                  <Stack direction="horizontal" gap={1.5} vAlign="end">
                    <Selector
                      label="人物"
                      size="sm"
                      variant="ghost"
                      width={160}
                      hasClear
                      options={entityOptions}
                      value={voice.entityId ?? null}
                      onChange={(value) =>
                        setVoices((current) =>
                          current.map((item, i) =>
                            i === index ? { ...item, entityId: value } : item,
                          ),
                        )
                      }
                    />
                    <TextInput
                      label="说话方式"
                      size="sm"
                      value={voice.style}
                      onChange={(style) =>
                        setVoices((current) =>
                          current.map((item, i) => (i === index ? { ...item, style } : item)),
                        )
                      }
                      placeholder="说话方式，如：说话简短"
                    />
                    <TextInput
                      label="口头禅"
                      size="sm"
                      value={voice.catchphrase}
                      onChange={(catchphrase) =>
                        setVoices((current) =>
                          current.map((item, i) => (i === index ? { ...item, catchphrase } : item)),
                        )
                      }
                      placeholder="口头禅"
                    />
                    <Button
                      label="删除口吻"
                      isIconOnly
                      size="sm"
                      variant="ghost"
                      tooltip="删除口吻"
                      icon={<Icon icon={TrashIcon} size="xsm" color="inherit" />}
                      onClick={() => setVoices((current) => current.filter((_, i) => i !== index))}
                    />
                  </Stack>
                </Stack>
              ))
            )}
            <Stack direction="horizontal" hAlign="end">
              <Button
                label="保存人物口吻"
                size="sm"
                variant="primary"
                onClick={() => void saveVoices(voices).then(() =>
                  showToast({ body: '人物口吻已保存', type: 'info', uniqueID: 'style-page' }),
                )}
              />
            </Stack>

            {/* 样章：一段，粘贴或从编辑器选区存入；启用即注入。 */}
            <Text type="label" color="secondary">
              样章
            </Text>
            {samples.map((sample) => (
              <Stack key={sample.id} className="codex-card ledger-row" direction="vertical" gap={1}>
                <Stack direction="horizontal" gap={1.5} vAlign="center" hAlign="between">
                  <Text type="supporting" color="secondary">
                    {sampleChars(sample.text)} 字
                    {sample.sourceChapterId ? ' · 来自编辑器' : ' · 粘贴'}
                  </Text>
                  <Stack direction="horizontal" gap={1.5} vAlign="center">
                    <Switch
                      label="启用"
                      size="sm"
                      value={sample.active}
                      onChange={(checked) => void toggleSample(sample.id, sample.text, checked)}
                    />
                    <Button
                      label="删除样章"
                      isIconOnly
                      size="sm"
                      variant="ghost"
                      tooltip="删除样章"
                      icon={<Icon icon={TrashIcon} size="xsm" color="inherit" />}
                      onClick={() => void deleteSample(sample.id)}
                    />
                  </Stack>
                </Stack>
                <Text type="body" className="codex-card-preview">
                  {sample.text}
                </Text>
              </Stack>
            ))}
            {samples.length === 0 ? (
              <Text type="supporting" color="secondary">
                还没有样章。粘贴一段（{MAX_SAMPLE_CHARS} 字内），或回工作台选中正文后点「存为样章」。
              </Text>
            ) : null}
            <SampleComposer
              hasSelection={selection.trim().length > 0}
              selectionChars={sampleChars(selection)}
              onPaste={(text) => void addSample(text, false)}
              onSelection={() => void addSample(selection, false)}
            />
          </Stack>
        </Stack>
      </Card>
    </Stack>
  );
}

/** 样章粘贴区：多行文本 + 「存为样章」；有编辑器选区时提供一键存入。 */
function SampleComposer({
  hasSelection,
  selectionChars,
  onPaste,
  onSelection,
}: {
  hasSelection: boolean;
  selectionChars: number;
  onPaste: (text: string) => void;
  onSelection: () => void;
}) {
  const [text, setText] = useState('');
  return (
    <Stack direction="vertical" gap={1}>
      <TextArea
        label="粘贴样章"
        value={text}
        onChange={setText}
        rows={4}
        placeholder={`粘贴一段 ${MAX_SAMPLE_CHARS} 字内的样章…`}
      />
      <Stack direction="horizontal" gap={1.5} vAlign="center" hAlign="end">
        <Text type="supporting" color="secondary">
          {sampleChars(text)} 字
        </Text>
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
