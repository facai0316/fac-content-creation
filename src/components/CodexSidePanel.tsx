import { useEffect } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Text } from '@astryxdesign/core/Text';
import { Button } from '@astryxdesign/core/Button';
import { Icon } from '@astryxdesign/core/Icon';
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
import { useProseRunStore } from '../stores/proseRunStore';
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

/** 右栏「作战图」tab：作战卡只读呈现、本次注入与文风预览三区。
    作战卡统一由流水线补卡产出，这里只做呈现与确认（ADR 0007 §9）。 */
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
  const loadStyleBook = useStyleStore((state) => state.loadBook);
  const profile = useStyleStore((state) => state.profile);
  const samples = useStyleStore((state) => state.samples);
  // 本章流水线运行：停在接受作战卡时，这里承接确认。
  const chapterRuns = useProseRunStore((state) =>
    chapter ? state.runsByChapter[chapter.id] : undefined,
  );
  const confirmCard = useProseRunStore((state) => state.confirmCard);
  const awaitingRun = (chapterRuns ?? []).find(
    (run) => run.state === 'awaiting_card',
  );
  const showToast = useToast();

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

  // 运行停在 awaiting_card 时补卡刚落库：重拉作战卡，展示补出的卡与冲突。
  const awaitingRunId = awaitingRun?.id ?? null;
  useEffect(() => {
    if (!awaitingRunId) return;
    void loadChapterData(chapter?.id ?? null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [awaitingRunId]);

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

  // 后端写前检查的冲突项是 { type, name, message } 对象。
  const conflicts: { type: string; name: string; message: string }[] = (() => {
    try {
      return JSON.parse(chapterPlan?.conflicts ?? '[]') as {
        type: string;
        name: string;
        message: string;
      }[];
    } catch {
      return [];
    }
  })();

  const activeSample = samples.find((sample) => sample.active);
  const castNames = (chapterPlan?.cast ?? []).map(
    (id) => entities.find((entity) => entity.id === id)?.name ?? id,
  );
  const locationName = chapterPlan?.locationId
    ? entities.find((entity) => entity.id === chapterPlan.locationId)?.name ?? ''
    : '';
  const threadTitles = (chapterPlan?.threads ?? []).map(
    (id) => codexThreads.find((thread) => thread.id === id)?.title ?? id,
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
      {chapterPlan ? (
        <Stack direction="vertical" gap={1.5}>
          {chapterPlan.intent ? (
            <Text type="supporting" color="secondary">
              意向：{chapterPlan.intent}
            </Text>
          ) : null}
          {chapterPlan.goal ? (
            <Text type="supporting" color="secondary">
              目标：{chapterPlan.goal}
            </Text>
          ) : null}
          {castNames.length > 0 ? (
            <Text type="supporting" color="secondary">
              出场：{castNames.join('、')}
            </Text>
          ) : null}
          {locationName ? (
            <Text type="supporting" color="secondary">
              地点：{locationName}
            </Text>
          ) : null}
          {threadTitles.length > 0 ? (
            <Text type="supporting" color="secondary">
              剧情线：{threadTitles.join('、')}
            </Text>
          ) : null}
          {chapterPlan.endingMood ? (
            <Text type="supporting" color="secondary">
              情绪落点：{chapterPlan.endingMood}
            </Text>
          ) : null}
          {conflicts.length > 0 ? (
            <Stack className="codex-card" direction="vertical" gap={0.5}>
              {conflicts.map((conflict) => (
                <Text key={`${conflict.type}:${conflict.name}`} type="supporting" color="secondary">
                  冲突：{conflict.message}
                </Text>
              ))}
            </Stack>
          ) : null}
          {/* 禁令与节拍只读呈现：作战卡是流水线的输入，这里不放生成正文的按钮。 */}
          {(chapterPlan?.constraints ?? []).length > 0 ||
          (chapterPlan?.beats ?? []).length > 0 ? (
            <Stack direction="vertical" gap={1}>
              {(chapterPlan?.constraints ?? []).length > 0 ? (
                <Stack direction="vertical" gap={0.5}>
                  {chapterPlan!.constraints.map((constraint, index) => (
                    <Text key={index} type="supporting" color="secondary">
                      禁令：{constraint}
                    </Text>
                  ))}
                </Stack>
              ) : null}
              {(chapterPlan?.beats ?? []).map((beat, index) => (
                <Stack key={index} className="codex-card" direction="vertical" gap={0.5}>
                  <Text type="supporting">
                    第 {index + 1} 拍 ·{' '}
                    {beat.cast
                      .map((id) => entities.find((entity) => entity.id === id)?.name ?? id)
                      .join('、')}
                  </Text>
                  <Text type="supporting" color="secondary">
                    目标：{beat.goal}
                  </Text>
                  <Text type="supporting" color="secondary">
                    阻碍：{beat.obstacle}
                  </Text>
                  <Text type="supporting" color="secondary">
                    离场：{beat.exitState}
                  </Text>
                </Stack>
              ))}
            </Stack>
          ) : null}
          {/* 运行停在接受作战卡：写前检查冲突已在上文展示，这里承接确认。 */}
          {awaitingRun ? (
            <Stack direction="vertical" gap={1}>
              <Button
                label="确认作战卡，继续写作"
                size="sm"
                variant="primary"
                onClick={() => {
                  void confirmCard(awaitingRun.id).catch((err: unknown) =>
                    showToast({ body: errorMessage(err), type: 'error', uniqueID: 'battle-plan' }),
                  );
                }}
              />
              <Text type="supporting" color="secondary">
                确认后以当前作战卡继续；不想按这张卡写，可在聊天面板停止运行。
              </Text>
            </Stack>
          ) : null}
        </Stack>
      ) : (
        <Text type="supporting" color="secondary">
          还没有作战卡。在聊天栏用「日常 / 偷懒 / 全托」模式开写时会自动补卡。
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
