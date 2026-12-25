import { useEffect, useState } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Text } from '@astryxdesign/core/Text';
import { Button } from '@astryxdesign/core/Button';
import { Icon } from '@astryxdesign/core/Icon';
import { TextArea } from '@astryxdesign/core/TextArea';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useToast } from '@astryxdesign/core/Toast';
import { BookOpenIcon } from '@heroicons/react/24/outline';
import { errorMessage } from '../api/client';
import { useMaintenanceTimer } from '../hooks/useMaintenanceTimer';
import {
  selectSelectedBook,
  selectSelectedChapter,
  useWorkspaceStore,
} from '../stores/workspaceStore';
import { useEditorStore } from '../stores/editorStore';
import { useCodexStore } from '../stores/codexStore';
import { useChapterPlanStore } from '../stores/chapterPlanStore';
import { useStyleStore } from '../stores/styleStore';
import type { CodexBriefTokens } from '../api/types';

/** 注入层 → 展示名（顺序即装配顺序）。 */
const TOKEN_LAYER_LABEL: Record<keyof CodexBriefTokens, string> = {
  system: '纪律',
  style: '文风',
  cornerstone: '基石',
  facts: '事实',
  threads: '剧情线',
  recapPlan: '前情·作战图',
  tail: '收尾',
};

/** 右栏「作战图」tab：作战图、本次注入与文风预览三区。
    预览与续写同源（codexPreview），所见即所得「AI 这次续写知道什么」。 */
export function CodexSidePanel() {
  // 维护耗时埋点：改作战图分项。
  useMaintenanceTimer('plan');
  const book = useWorkspaceStore(selectSelectedBook);
  const chapter = useWorkspaceStore(selectSelectedChapter);
  const content = useEditorStore((state) => state.content);
  const loadCodex = useCodexStore((state) => state.loadBook);
  const loadPreview = useCodexStore((state) => state.loadPreview);
  const preview = useCodexStore((state) => state.preview);
  const entities = useCodexStore((state) => state.entities);
  const loadPlanBook = useChapterPlanStore((state) => state.loadBook);
  const loadChapterData = useChapterPlanStore((state) => state.loadChapter);
  const chapterPlan = useChapterPlanStore((state) => state.chapterPlan);
  const generatePlan = useChapterPlanStore((state) => state.generatePlan);
  const saveChapterPlan = useChapterPlanStore((state) => state.saveChapterPlan);
  const loadStyleBook = useStyleStore((state) => state.loadBook);
  const profile = useStyleStore((state) => state.profile);
  const samples = useStyleStore((state) => state.samples);
  const showToast = useToast();

  // 意向输入与可编辑字段草稿：换章/重新生成后以最新作战图为准。
  const [intent, setIntent] = useState('');
  const [goal, setGoal] = useState('');
  const [castInput, setCastInput] = useState('');
  const [locationInput, setLocationInput] = useState('');
  const [threadsInput, setThreadsInput] = useState('');
  const [endingMood, setEndingMood] = useState('');
  const [isGenerating, setIsGenerating] = useState(false);

  useEffect(() => {
    void loadCodex(book?.id ?? null);
    void loadPlanBook(book?.id ?? null);
    void loadStyleBook(book?.id ?? null);
  }, [book?.id, loadCodex, loadPlanBook, loadStyleBook]);

  // 换章时拉作战图并刷新注入预览（正文尾部取当前草稿的末段）。
  useEffect(() => {
    if (!book || !chapter) return;
    void loadChapterData(chapter.id);
    const tail = `${chapter.title}\n${content.slice(-2000)}`;
    void loadPreview(chapter.id, tail);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [book?.id, chapter?.id, loadChapterData, loadPreview]);

  const codexThreads = useCodexStore((state) => state.threads);

  // 作战图变化（生成 / 保存 / 换章）后重置字段草稿。
  useEffect(() => {
    setGoal(chapterPlan?.goal ?? '');
    setEndingMood(chapterPlan?.endingMood ?? '');
    setCastInput(
      (chapterPlan?.cast ?? [])
        .map((id) => entities.find((entity) => entity.id === id)?.name ?? id)
        .join('、'),
    );
    setLocationInput(
      chapterPlan?.locationId
        ? entities.find((entity) => entity.id === chapterPlan.locationId)?.name ?? ''
        : '',
    );
    setThreadsInput(
      (chapterPlan?.threads ?? [])
        .map((id) => codexThreads.find((thread) => thread.id === id)?.title ?? id)
        .join('、'),
    );
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [chapterPlan?.updatedAt, chapterPlan?.chapterId]);

  if (!book || !chapter) {
    return (
      <Stack className="side-empty" hAlign="center" vAlign="center" gap={2}>
        <Icon icon={BookOpenIcon} size="sm" color="secondary" />
        <Text type="supporting" color="secondary">
          选一本书并打开章节后，这里会显示本章作战图与注入预览。
        </Text>
      </Stack>
    );
  }

  const conflicts: string[] = (() => {
    try {
      return JSON.parse(chapterPlan?.conflicts ?? '[]') as string[];
    } catch {
      return [];
    }
  })();

  /** 名字（含别名）→ 实体 id；匹配不上丢弃，与后端口径一致。 */
  const resolveCast = (input: string) =>
    input
      .split(/[、,，]/)
      .map((item) => item.trim())
      .filter(Boolean)
      .map((name) =>
        entities.find(
          (entity) =>
            entity.name === name || entity.aliases.some((alias) => alias === name),
        )?.id ?? null,
      )
      .filter((id): id is string => id !== null);

  const resolveLocation = (input: string) => {
    const name = input.trim();
    if (!name) return null;
    return (
      entities.find((entity) => entity.name === name) ??
      entities.find(
        (entity) =>
          entity.category === 'location' &&
          entity.aliases.some((alias) => alias === name),
      )
    )?.id ?? null;
  };

  /** 剧情线标题 → id；匹配不上丢弃。 */
  const resolveThreads = (input: string) =>
    input
      .split(/[、,，]/)
      .map((item) => item.trim())
      .filter(Boolean)
      .map((title) => codexThreads.find((thread) => thread.title === title)?.id ?? null)
      .filter((id): id is string => id !== null);

  const generate = async () => {
    setIsGenerating(true);
    try {
      await generatePlan(book.id, chapter.id, intent.trim() || null);
    } catch (err) {
      showToast({ body: errorMessage(err), type: 'error', uniqueID: 'battle-plan' });
    } finally {
      setIsGenerating(false);
    }
  };

  const savePlan = async () => {
    try {
      await saveChapterPlan(book.id, {
        chapterId: chapter.id,
        goal: goal.trim() || null,
        cast: resolveCast(castInput),
        locationId: resolveLocation(locationInput),
        threads: resolveThreads(threadsInput),
        endingMood: endingMood.trim() || null,
      });
      const tail = `${chapter.title}\n${content.slice(-2000)}`;
      await loadPreview(chapter.id, tail);
      showToast({ body: '作战图已保存', type: 'info', uniqueID: 'battle-plan' });
    } catch (err) {
      showToast({ body: errorMessage(err), type: 'error', uniqueID: 'battle-plan' });
    }
  };

  const activeSample = samples.find((sample) => sample.active);
  const castNames = (chapterPlan?.cast ?? []).map(
    (id) => entities.find((entity) => entity.id === id)?.name ?? id,
  );
  const castVoices = (profile?.characterVoice ?? []).filter((voice) => {
    if (!voice.entityId) return false;
    const entity = entities.find((item) => item.id === voice.entityId);
    return castNames.includes(entity?.name ?? '');
  });

  const tokenLayers = preview
    ? (Object.entries(preview.tokens) as [keyof CodexBriefTokens, number][])
    : [];

  return (
    <Stack direction="vertical" gap={2}>
      <Text type="label" color="secondary">
        作战图
      </Text>
      <TextArea
        label="本章意向"
        value={intent}
        onChange={setIntent}
        rows={2}
        placeholder="一到三句：这一章要发生什么？"
      />
      <Button
        label={isGenerating ? '生成中…' : '生成作战图'}
        size="sm"
        variant="primary"
        isDisabled={isGenerating}
        onClick={() => void generate()}
      />
      {chapterPlan ? (
        <Stack direction="vertical" gap={1.5}>
          <TextInput label="目标" value={goal} onChange={setGoal} />
          <TextInput
            label="出场人物（、分隔）"
            value={castInput}
            onChange={setCastInput}
          />
          <TextInput label="地点" value={locationInput} onChange={setLocationInput} />
          <TextInput
            label="要接的剧情线（标题、分隔）"
            value={threadsInput}
            onChange={setThreadsInput}
          />
          <TextInput label="情绪落点" value={endingMood} onChange={setEndingMood} />
          <Stack direction="horizontal" hAlign="end">
            <Button label="保存" size="sm" variant="primary" onClick={() => void savePlan()} />
          </Stack>
          {conflicts.length > 0 ? (
            <Stack className="codex-card" direction="vertical" gap={0.5}>
              {conflicts.map((conflict) => (
                <Text key={conflict} type="supporting" color="secondary">
                  冲突：{conflict}
                </Text>
              ))}
            </Stack>
          ) : null}
        </Stack>
      ) : (
        <Text type="supporting" color="secondary">
          还没有作战图。写一句意向点「生成」，或直接开写。
        </Text>
      )}

      <Text type="label" color="secondary">
        本次注入
      </Text>
      {preview ? (
        <Stack direction="vertical" gap={0.5}>
          {tokenLayers.map(([layer, tokens]) => (
            <Stack key={layer} direction="horizontal" hAlign="between" vAlign="center">
              <Text type="supporting" color="secondary">
                {TOKEN_LAYER_LABEL[layer]}
              </Text>
              <Text type="supporting" color="secondary">
                {tokens} token
              </Text>
            </Stack>
          ))}
          <Text type="supporting" color="secondary">
            出场 {preview.brief.facts.length} 组 · 剧情线 {preview.brief.threads.length} 条
            {preview.brief.fresh.length > 0 ? ` · 本章新生效 ${preview.brief.fresh.length} 条` : ''}
          </Text>
          {preview.dropped.length > 0 ? (
            <Text type="supporting" color="secondary">
              已裁掉 {preview.dropped.length} 条：{preview.dropped.join('；')}
            </Text>
          ) : null}
        </Stack>
      ) : (
        <Text type="supporting" color="secondary">
          注入预览加载中。
        </Text>
      )}

      <Text type="label" color="secondary">
        文风预览
      </Text>
      {activeSample ? (
        <Stack className="codex-card" direction="vertical" gap={0.5}>
          <Text type="body" className="codex-card-preview">
            {activeSample.text}
          </Text>
        </Stack>
      ) : (
        <Text type="supporting" color="secondary">
          未启用样章。到「文风」页选择一段。
        </Text>
      )}
      {castVoices.length > 0 ? (
        <Stack direction="vertical" gap={0.5}>
          {castVoices.map((voice, index) => (
            <Text key={index} type="supporting" color="secondary">
              口吻：{voice.style}
              {voice.catchphrase ? `（${voice.catchphrase}）` : ''}
            </Text>
          ))}
        </Stack>
      ) : null}
    </Stack>
  );
}
