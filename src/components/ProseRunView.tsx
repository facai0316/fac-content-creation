import { useEffect, useRef, useState } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { Badge } from '@astryxdesign/core/Badge';
import { CheckIcon, ChevronDownIcon } from '@heroicons/react/24/outline';
import { useProseRunStore, RUNNING_STATES } from '../stores/proseRunStore';
import type { ProseLogEntry, ProseRun, ProseRunState, ProseStep } from '../api/types';

/** 档位与状态的展示文案（与 ADR 0007 的过程卡约定一致）。 */
const TIER_LABEL: Record<ProseRun['tier'], string> = {
  daily: '日常',
  lazy: '偷懒',
  auto: '全托',
};

const STATE_LABEL: Record<ProseRunState, string> = {
  awaiting_card: '待确认作战卡',
  choosing: '选择走向中',
  filling_card: '补卡中',
  writing: '写作中',
  // 旧状态（ADR 0008 前的运行）：恢复时后端会归一到新状态，文案保留兼容。
  drafting: '写作中',
  reviewing: '审核中',
  revising: '重写中',
  capped: '待你决定',
  landed: '已入稿',
  finished: '已完成',
  blocked: '已中止',
};

/** 头部脉冲点的状态：running 呼吸 / done 绿点 / blocked 黄点 / waiting 黄点静止。 */
type WolStatus = 'running' | 'waiting' | 'done' | 'blocked';

interface OutlineOptionJson {
  id: string;
  summary: string;
  offPlan?: boolean;
}

function logPayload(entry: ProseLogEntry | undefined): Record<string, unknown> {
  if (!entry || entry.payload == null || typeof entry.payload !== 'object') return {};
  return entry.payload as Record<string, unknown>;
}

function outlineOptions(run: ProseRun): OutlineOptionJson[] {
  const beat = run.beatIndex;
  const entry = [...run.log]
    .reverse()
    .find((item) => item.kind === 'outlines' && item.beat === beat);
  const options = logPayload(entry)['options'];
  return Array.isArray(options) ? (options as OutlineOptionJson[]) : [];
}

function lastLog(run: ProseRun, kind: string, beat?: number): ProseLogEntry | undefined {
  return [...run.log]
    .reverse()
    .find(
      (item) =>
        item.kind === kind && (beat === undefined || item.beat === beat),
    );
}

/** 计时钟（Working Out Loud）：推进中每 100ms 刷新，离开推进态冻结在最后读数。 */
function useElapsed(run: ProseRun, running: boolean): number {
  const startedAt = useProseRunStore((state) => state.startedAtByRun[run.id]);
  const [elapsed, setElapsed] = useState(0);
  useEffect(() => {
    if (!running || startedAt == null) return;
    const tick = () => setElapsed((Date.now() - startedAt) / 1000);
    tick();
    const timer = setInterval(tick, 100);
    return () => clearInterval(timer);
  }, [running, startedAt]);
  return elapsed;
}

/** 流式详情框：滑入 + 限高，内容变化时自动滚到底（思考窗口/出文增量同用）。 */
function DetailBox({ text }: { text: string }) {
  const ref = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    const el = ref.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [text]);
  return (
    <div ref={ref} className="prose-wol-detail">
      {text}
    </div>
  );
}

/** 头部：脉冲点 + 主/副标题 + 等宽计时钟 + 折叠箭头，整行可点。 */
function WolHeader({
  status,
  title,
  subtitle,
  elapsed,
  open,
  onToggle,
}: {
  status: WolStatus;
  title: string;
  subtitle: string;
  elapsed: number | null;
  open: boolean;
  onToggle: () => void;
}) {
  return (
    <button
      type="button"
      className="prose-wol-header"
      aria-expanded={open}
      onClick={onToggle}
    >
      <span className="prose-wol-dot" data-status={status} aria-hidden />
      <span className="prose-wol-title">
        <Text type="label" display="block">
          {title}
        </Text>
        <Text type="supporting" color="secondary" display="block">
          {subtitle}
        </Text>
      </span>
      {elapsed != null ? (
        <span className="prose-wol-clock" aria-label={`${elapsed.toFixed(1)} 秒`}>
          {elapsed.toFixed(1)}s
        </span>
      ) : null}
      <span className="prose-wol-chevron" data-open={open} aria-hidden>
        <ChevronDownIcon />
      </span>
    </button>
  );
}

/** 步骤状态点：done 实心打勾 / active 旋转描边 / pending 淡描边。 */
function StepMark({ state }: { state: 'done' | 'active' | 'pending' }) {
  return (
    <span className="prose-wol-mark" data-state={state} aria-hidden>
      {state === 'done' ? (
        <CheckIcon className="prose-wol-check" strokeWidth={3} />
      ) : null}
    </span>
  );
}

/** 垂直轨道步骤（Working Out Loud rail）：当前拍的 agentStep 日志逐条打点，
    推进中最后一步转圈；更早的步骤折叠，点「展开」看全量。 */
function StepRail({ run, running }: { run: ProseRun; running: boolean }) {
  const [showAll, setShowAll] = useState(false);
  const steps = run.log.filter(
    (item) => item.kind === 'agentStep' && item.beat === run.beatIndex,
  );
  if (steps.length === 0) return null;
  const VISIBLE = 3;
  const hidden = steps.length - VISIBLE;
  const visible = showAll || hidden <= 0 ? steps : steps.slice(hidden);
  return (
    <Stack direction="vertical" gap={1}>
      <ol className="prose-wol-rail">
        {visible.map((step, index) => {
          const isLast = index === visible.length - 1;
          const state = isLast && running ? 'active' : 'done';
          return (
            <li className="prose-wol-rail-item" key={step.seq}>
              <StepMark state={state} />
              <span className="prose-wol-title">
                <Text type="supporting" color={state === 'active' ? undefined : 'secondary'}>
                  {String(logPayload(step)['label'] ?? '')}
                </Text>
              </span>
            </li>
          );
        })}
      </ol>
      {hidden > 0 ? (
        <Button
          label={showAll ? '收起更早的步骤' : `展开更早的 ${hidden} 步`}
          size="sm"
          variant="ghost"
          onClick={() => setShowAll((value) => !value)}
        />
      ) : null}
    </Stack>
  );
}

/** 瞬时过程（prose://step）：思考流式 / 补卡产出 / 收尾叙述，渲染成
    轨道下的滑入详情框；标签行带思考字数与耗时活性。 */
function LiveDetail({ step }: { step: ProseStep | undefined }) {
  if (!step) return null;
  const seconds = step.thinkingElapsedMs != null
    ? Math.floor(step.thinkingElapsedMs / 1000)
    : null;
  const totalK = step.thinkingTotalChars != null
    ? `${(step.thinkingTotalChars / 1000).toFixed(1)}k`
    : null;
  return (
    <Stack direction="vertical" gap={0.5}>
      {step.kind === 'thinking' && (seconds != null || totalK != null) ? (
        <Text type="supporting" color="secondary">
          {[step.label, seconds != null ? `${seconds}秒` : null, totalK != null ? `${totalK}字` : null]
            .filter(Boolean)
            .join(' · ')}
        </Text>
      ) : null}
      {step.detail ? <DetailBox text={step.detail} /> : null}
    </Stack>
  );
}

/** 梗概按钮 + 可留空的补充说明输入框；点选梗概时一并提交。 */
function OutlineChooser({ run }: { run: ProseRun }) {
  const choose = useProseRunStore((state) => state.choose);
  const [supplement, setSupplement] = useState('');
  const options = outlineOptions(run);
  if (options.length === 0) return null;
  return (
    <Stack direction="vertical" gap={2}>
      <Stack direction="vertical" gap={1}>
        {options.map((option) => (
          <Stack key={option.id} direction="horizontal" gap={2} vAlign="center">
            <Button
              label={option.summary}
              size="sm"
              variant="secondary"
              onClick={() =>
                void choose(run.id, option.id, supplement.trim() || undefined)
              }
            />
            {option.offPlan ? <Badge variant="warning" label="偏离计划" /> : null}
          </Stack>
        ))}
      </Stack>
      <Text type="supporting" color="secondary">
        对下一段的补充（可留空）
      </Text>
      <textarea
        className="prose-run-supplement"
        value={supplement}
        placeholder="想强调的细节、语气或禁令…"
        onChange={(event) => setSupplement(event.target.value)}
      />
    </Stack>
  );
}

/** 封顶裁决：审核问题列表 + 照样入稿 / 带意见重写（意见必填）。 */
function CappedResolver({ run }: { run: ProseRun }) {
  const resolveCapped = useProseRunStore((state) => state.resolveCapped);
  const [feedback, setFeedback] = useState('');
  const issues = logPayload(lastLog(run, 'review'))['issues'];
  const list = Array.isArray(issues) ? (issues as string[]) : [];
  return (
    <Stack direction="vertical" gap={2}>
      {list.length > 0 ? (
        <Stack direction="vertical" gap={0.5}>
          {list.map((issue, index) => (
            <Text key={index} type="supporting">
              · {String(issue)}
            </Text>
          ))}
        </Stack>
      ) : (
        <Text type="supporting" color="secondary">
          审核未通过，但没有留下具体问题。
        </Text>
      )}
      <Stack direction="horizontal" gap={2} vAlign="center">
        <Button
          label="照样入稿"
          size="sm"
          variant="secondary"
          onClick={() => void resolveCapped(run.id, 'accept')}
        />
        <Button
          label="带意见重写"
          size="sm"
          variant="primary"
          isDisabled={!feedback.trim()}
          onClick={() =>
            void resolveCapped(run.id, 'revise', feedback.trim())
          }
        />
        <textarea
          className="prose-run-supplement prose-run-supplement--inline"
          value={feedback}
          placeholder="重写意见（必填）"
          onChange={(event) => setFeedback(event.target.value)}
        />
      </Stack>
    </Stack>
  );
}

/** 原位重写（06）：日常档已入稿且最近一拍通过审核时，可提修改意见原位重写。 */
function ReviseComposer({ run }: { run: ProseRun }) {
  const reviseLastBeat = useProseRunStore((state) => state.reviseLastBeat);
  const [feedback, setFeedback] = useState('');
  if (run.tier !== 'daily') return null;
  if (run.state !== 'landed' && run.state !== 'finished') return null;
  const landed = lastLog(run, 'landed');
  if (!landed || logPayload(landed)['passedReview'] === false) return null;
  return (
    <Stack direction="vertical" gap={1}>
      <Text type="supporting" color="secondary">
        对刚入稿这一段不满意？提一条修改意见，整段原位重写。
      </Text>
      <Stack direction="horizontal" gap={2} vAlign="center">
        <textarea
          className="prose-run-supplement prose-run-supplement--inline"
          value={feedback}
          placeholder="修改意见（必填）"
          onChange={(event) => setFeedback(event.target.value)}
        />
        <Button
          label="提修改意见"
          size="sm"
          variant="secondary"
          isDisabled={!feedback.trim()}
          onClick={() => {
            const text = feedback.trim();
            setFeedback('');
            void reviseLastBeat(run.bookId, run.chapterId, text);
          }}
        />
      </Stack>
    </Stack>
  );
}

/** 全托档的「从这里重写」：两步确认，说明该拍及之后的几拍会被撤掉。 */
function RollbackButton({ run, beat }: { run: ProseRun; beat: number }) {
  const rollback = useProseRunStore((state) => state.rollback);
  const [confirming, setConfirming] = useState(false);
  if (!confirming) {
    return (
      <Button
        label="从这里重写"
        size="sm"
        variant="ghost"
        onClick={() => setConfirming(true)}
      />
    );
  }
  const removed = run.log.filter(
    (item) => item.kind === 'landed' && item.beat >= beat,
  ).length;
  return (
    <Stack direction="horizontal" gap={1} vAlign="center">
      <Text type="supporting" color="secondary">
        将撤掉第 {beat + 1} 拍起的 {removed} 拍并重新生成
      </Text>
      <Button
        label="确认"
        size="sm"
        variant="primary"
        onClick={() => {
          setConfirming(false);
          void rollback(run.id, beat);
        }}
      />
      <Button label="取消" size="sm" variant="ghost" onClick={() => setConfirming(false)} />
    </Stack>
  );
}

/** 单个运行的历史条目：全托档展示每一拍选的梗概；未过审的拍标注。
    全托档终态下每一拍旁边可「从这里重写」（06 回滚）。 */
function RunHistory({ run }: { run: ProseRun }) {
  const choices = run.log.filter((item) => item.kind === 'choice');
  const landings = run.log.filter((item) => item.kind === 'landed');
  const showAutoChoices = run.tier === 'auto' && choices.length > 0;
  const canRollback =
    run.tier === 'auto' && (run.state === 'finished' || run.state === 'blocked');
  if (!showAutoChoices && landings.length === 0) return null;
  return (
    <Stack direction="vertical" gap={1}>
      {showAutoChoices
        ? choices.map((entry) => {
            const payload = logPayload(entry);
            return (
              <Text key={`choice-${entry.seq}`} type="supporting" color="secondary">
                第 {entry.beat + 1} 拍选了：{String(payload['summary'] ?? '')}
                {payload['offPlan'] === true ? '（偏离计划）' : ''}
              </Text>
            );
          })
        : null}
      {landings.map((entry) => {
        const payload = logPayload(entry);
        const passed = payload['passedReview'] !== false;
        return (
          <Stack key={`landed-${entry.seq}`} direction="vertical" gap={0.5}>
            {passed ? null : <Badge variant="warning" label="未通过审核" />}
            <Text type="supporting">{String(payload['text'] ?? '')}</Text>
            {canRollback ? <RollbackButton run={run} beat={entry.beat} /> : null}
          </Stack>
        );
      })}
    </Stack>
  );
}

/** 流水线过程卡（Working Out Loud 形态）：头部一行带脉冲点与计时钟，
    整行可点折叠；体内是轨道步骤、流式详情与等待点。运行终态自动折叠成
    一行摘要。样式见 app.css .prose-run-card / .prose-wol-*（参考
    devl.dev working-out-loud 以项目组件与 token 原生重写）。 */
export function ProseRunView({ run }: { run: ProseRun }) {
  const chunk = useProseRunStore(
    (state) => state.chunksByRun[run.id]?.[run.beatIndex],
  );
  const liveStep = useProseRunStore((state) => state.liveStepByRun[run.id]);
  const cancel = useProseRunStore((state) => state.cancel);
  const running = RUNNING_STATES.includes(run.state);
  const elapsed = useElapsed(run, running);
  const blockedReason = String(
    logPayload(lastLog(run, 'blocked'))['reason'] ?? '',
  );

  // 折叠：推进中默认展开；终态（finished/blocked）自动收成一行摘要，
  // 用户手动展开过（userToggled）则不抢操作。
  const [open, setOpen] = useState(true);
  const userToggled = useRef(false);
  const terminal = run.state === 'finished' || run.state === 'blocked';
  useEffect(() => {
    if (terminal && !userToggled.current) setOpen(false);
  }, [terminal]);

  const status: WolStatus = running
    ? 'running'
    : terminal
      ? run.state === 'blocked'
        ? 'blocked'
        : 'done'
      : 'waiting';

  const landings = run.log.filter((item) => item.kind === 'landed');
  const beatTotal = Math.max(run.beatCount, run.beatIndex + 1);
  const title =
    run.state === 'finished'
      ? `已完成 · ${landings.length || run.beatIndex + 1} 拍入稿`
      : run.state === 'blocked'
        ? '已中止'
        : `${TIER_LABEL[run.tier]} · 第 ${run.beatIndex + 1} 拍 / 共 ${beatTotal} 拍`;

  const lastStepLabel = [...run.log]
    .reverse()
    .find((item) => item.kind === 'agentStep' && item.beat === run.beatIndex);
  const subtitle =
    run.state === 'blocked'
      ? blockedReason || STATE_LABEL[run.state]
      : run.state === 'finished'
        ? `共 ${(elapsed || 0).toFixed(1)}s · ${STATE_LABEL[run.state]}`
        : running
          ? String(logPayload(lastStepLabel)['label'] ?? '') ||
            liveStep?.label ||
            (run.state === 'filling_card' ? '正在补卡…' : '正在出文…')
          : STATE_LABEL[run.state];

  return (
    <Stack className="prose-run-card" direction="vertical" gap={2}>
      <WolHeader
        status={status}
        title={title}
        subtitle={subtitle}
        elapsed={running ? elapsed : null}
        open={open}
        onToggle={() => {
          userToggled.current = true;
          setOpen((value) => !value);
        }}
      />

      <div className="prose-wol-collapse" data-open={open}>
        <div>
          <Stack direction="vertical" gap={2}>
            {run.state === 'awaiting_card' ? (
              <Text type="supporting" color="secondary">
                本章作战卡需要你确认，见右侧作战图面板。
              </Text>
            ) : null}

            {run.state === 'choosing' ? <OutlineChooser run={run} /> : null}

            <StepRail run={run} running={running} />

            {running ? (
              <Stack direction="vertical" gap={2}>
                <LiveDetail step={liveStep} />
                {chunk ? (
                  <DetailBox text={chunk} />
                ) : liveStep == null ? (
                  <Text type="supporting" color="secondary">
                    {run.state === 'filling_card' ? '正在补卡…' : '正在出文…'}
                  </Text>
                ) : null}
                <Stack direction="horizontal">
                  <Button
                    label="停止"
                    size="sm"
                    variant="ghost"
                    onClick={() => void cancel(run.id)}
                  />
                </Stack>
              </Stack>
            ) : null}

            {run.state === 'capped' ? <CappedResolver run={run} /> : null}

            {run.state === 'landed' || run.state === 'finished' ? (
              <Stack direction="vertical" gap={2}>
                <RunHistory run={run} />
                <ReviseComposer run={run} />
              </Stack>
            ) : null}

            {run.state === 'blocked' && blockedReason ? (
              <Text type="supporting" color="secondary">
                {blockedReason}
              </Text>
            ) : null}
          </Stack>
        </div>
      </div>
    </Stack>
  );
}
