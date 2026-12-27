import { create } from 'zustand';
import { listen } from '@tauri-apps/api/event';
import { api, isTauri } from '../api/client';
import { errorMessage } from '../api/client';
import { useEditorStore } from './editorStore';
import type { ProseChunk, ProseRun, ProseRunStartInput, ProseStep, ProseUpdate } from '../api/types';

/** 推进中状态：过程卡显示流式草稿与停止按钮，编辑器随之只读；
    filling_card/writing 为 ADR 0008 的 Agent 主导状态，旧三态保留兼容。 */
export const RUNNING_STATES: ProseRun['state'][] = [
  'filling_card',
  'writing',
  'drafting',
  'reviewing',
  'revising',
];

type ProseRunStore = {
  /** chapterId -> 本章运行（创建时间升序）。 */
  runsByChapter: Record<string, ProseRun[]>;
  /** runId -> 各拍流式累计文本（prose://chunk，03 的过程卡消费）。 */
  chunksByRun: Record<string, Record<number, string>>;
  /** runId -> 最新一条瞬时过程事件（prose://step：思考/补卡产出/收尾叙述）；
      不落库，运行状态或拍次变化时清掉，过程卡只在推进中展示。 */
  liveStepByRun: Record<string, ProseStep | undefined>;
  /** runId -> 首次进入推进中状态的本地时间戳（过程卡计时钟数据源；
      终态保留用于「共耗时」摘要，运行 DTO 不带时间字段）。 */
  startedAtByRun: Record<string, number>;
  /** 拉取本章全部运行（创建时间升序）。 */
  loadRuns: (chapterId: string | null) => Promise<void>;
  /** 事件到达或本地变更后合并一条运行。 */
  upsert: (run: ProseRun) => void;
  /** 建立 prose://update 与 prose://chunk、prose://step 订阅，返回取消函数；幂等，由工作台页面挂载时调用一次。 */
  subscribe: () => () => void;
  /** 启动一次运行（推进由后台任务发起，状态经事件与返回值 upsert）。 */
  start: (input: ProseRunStartInput) => Promise<ProseRun>;
  /** 作战图面板确认当前卡。 */
  confirmCard: (runId: string) => Promise<ProseRun>;
  /** 选梗概（偷懒/日常档）。 */
  choose: (runId: string, optionId: string, supplement?: string) => Promise<ProseRun>;
  /** 修订封顶裁决：accept 入稿，revise 带意见重开一轮。 */
  resolveCapped: (runId: string, action: 'accept' | 'revise', feedback?: string) => Promise<ProseRun>;
  /** 恢复推进（filling_card / writing；旧运行的 drafting / reviewing / revising 后端同样受理）。 */
  resume: (runId: string) => Promise<ProseRun>;
  /** 原位重写：日常档对最近一拍提修改意见后新建运行。 */
  reviseLastBeat: (bookId: string, chapterId: string, feedback: string) => Promise<ProseRun>;
  /** 回滚：全托档撤掉 toBeat 起的入稿文本，从该拍重新推进。 */
  rollback: (runId: string, toBeat: number) => Promise<ProseRun>;
  /** 取消运行。 */
  cancel: (runId: string) => Promise<ProseRun>;
};

/** 统一包装：upsert 返回的运行，错误转成可展示文案后向上抛。 */
async function runCommand(
  action: () => Promise<{ run: ProseRun; chapterContent?: string }>,
): Promise<ProseRun> {
  try {
    const outcome = await action();
    return outcome.run;
  } catch (error) {
    // 错误不静默吞掉：向上抛给调用方弹 Toast。
    throw new Error(errorMessage(error));
  }
}

export const useProseRunStore = create<ProseRunStore>()((set, get) => {
  let unlisten: (() => void) | null = null;

  const upsertOutcome = (outcome: { run: ProseRun; chapterContent?: string }) => {
    get().upsert(outcome.run);
    return outcome;
  };

  return {
    runsByChapter: {},
    chunksByRun: {},
    liveStepByRun: {},
    startedAtByRun: {},

    loadRuns: async (chapterId) => {
      if (!chapterId) return;
      try {
        const runs = await api.listProseRuns(chapterId);
        set((state) => ({
          runsByChapter: { ...state.runsByChapter, [chapterId]: runs },
        }));
      } catch {
        // 拉取失败不打断工作台；运行事件到达时会经 upsert 补上。
      }
    },

    upsert: (run) => {
      set((state) => {
        const list = state.runsByChapter[run.chapterId] ?? [];
        const previous = list.find((item) => item.id === run.id);
        const next = list.some((item) => item.id === run.id)
          ? list.map((item) => (item.id === run.id ? run : item))
          : [...list, run];
        // 状态或拍次变化：上一阶段的瞬时过程事件（思考/补卡产出）已过期，清掉。
        const liveStepByRun =
          previous && previous.state === run.state && previous.beatIndex === run.beatIndex
            ? state.liveStepByRun
            : { ...state.liveStepByRun, [run.id]: undefined };
        // 首次进入推进中：记本地起始时间给计时钟；终态保留供耗时摘要。
        const startedAtByRun = RUNNING_STATES.includes(run.state)
          ? (state.startedAtByRun[run.id] != null
            ? state.startedAtByRun
            : { ...state.startedAtByRun, [run.id]: Date.now() })
          : state.startedAtByRun;
        return {
          runsByChapter: { ...state.runsByChapter, [run.chapterId]: next },
          liveStepByRun,
          startedAtByRun,
        };
      });
    },

    start: async (input) =>
      runCommand(async () => upsertOutcome(await api.startProseRun(input))),
    confirmCard: async (runId) =>
      runCommand(async () => upsertOutcome(await api.confirmProseCard(runId))),
    choose: async (runId, optionId, supplement) =>
      runCommand(async () =>
        upsertOutcome(await api.chooseOutline(runId, optionId, supplement)),
      ),
    resolveCapped: async (runId, action, feedback) =>
      runCommand(async () =>
        upsertOutcome(await api.resolveCapped(runId, action, feedback)),
      ),
    resume: async (runId) =>
      runCommand(async () => upsertOutcome(await api.resumeProseRun(runId))),
    reviseLastBeat: async (bookId, chapterId, feedback) =>
      runCommand(async () =>
        upsertOutcome(await api.reviseLastBeat(bookId, chapterId, feedback)),
      ),
    rollback: async (runId, toBeat) =>
      runCommand(async () => upsertOutcome(await api.rollbackProseRun(runId, toBeat))),
    cancel: async (runId) => {
      try {
        const run = await api.cancelProseRun(runId);
        get().upsert(run);
        return run;
      } catch (error) {
        throw new Error(errorMessage(error));
      }
    },

    subscribe: () => {
      if (!isTauri || unlisten) return () => {};
      let disposed = false;
      void Promise.all([
        listen<ProseUpdate>('prose://update', (event) => {
          get().upsert(event.payload.run);
          // 入稿带最新正文：同步进编辑器（自动保存照常走，内容与库内一致）。
          const content = event.payload.chapterContent;
          if (content != null) {
            useEditorStore.getState().replaceContent(content);
          }
        }),
        listen<ProseChunk>('prose://chunk', (event) => {
          const { runId, beat, delta } = event.payload;
          set((state) => {
            const byBeat = state.chunksByRun[runId] ?? {};
            return {
              chunksByRun: {
                ...state.chunksByRun,
                [runId]: { ...byBeat, [beat]: (byBeat[beat] ?? '') + delta },
              },
            };
          });
        }),
        listen<ProseStep>('prose://step', (event) => {
          const { runId } = event.payload;
          set((state) => ({
            liveStepByRun: { ...state.liveStepByRun, [runId]: event.payload },
          }));
        }),
      ])
        .then((unlisteners) => {
          // 工作台已在等待期内卸载：立即退订，避免泄漏。
          if (disposed) {
            unlisteners.forEach((fn) => fn());
            return;
          }
          unlisten = () => unlisteners.forEach((fn) => fn());
        })
        .catch(() => {
          // 非 Tauri 环境或订阅失败：静默，预览页无流水线事件。
        });
      return () => {
        disposed = true;
        unlisten?.();
        unlisten = null;
      };
    },
  };
});
