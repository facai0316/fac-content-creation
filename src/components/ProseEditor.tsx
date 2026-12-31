import { useEffect, useRef, useState } from 'react';
import type { RefObject } from 'react';
import {
  Compartment,
  EditorState,
  StateEffect,
  StateField,
} from '@codemirror/state';
import {
  Decoration,
  EditorView,
  drawSelection,
  dropCursor,
  highlightSpecialChars,
  keymap,
  lineNumbers,
  placeholder as cmPlaceholder,
  rectangularSelection,
  crosshairCursor,
} from '@codemirror/view';
import type { DecorationSet } from '@codemirror/view';
import { defaultKeymap, history, historyKeymap } from '@codemirror/commands';
import { search, searchKeymap } from '@codemirror/search';

/* CodeMirror 搜索面板文案汉化（phrases 逐条对应官方 locale 表）。 */
const zhPhrases = EditorState.phrases.of({
  Find: '查找',
  Replace: '替换',
  next: '下一个',
  previous: '上一个',
  all: '全部',
  'match case': '区分大小写',
  regexp: '正则',
  'by word': '整词',
  'line break': '换行符',
  'replace all': '全部替换',
  close: '关闭',
  'current match': '当前匹配',
  'replaced $ matches': '已替换 $ 处',
  'replaced match on line $': '第 $ 行的匹配已替换',
  'on line': '行',
  'Go to line': '跳转到行',
  'go to line': '跳转到行',
  'Use Tab to go between fields': '用 Tab 在输入框之间切换',
  'from': '从',
  'to': '到',
});

/* 正文排版主题：与原 textarea 同一套 serif / 字号 / 行距，透明底融入卡片。
   gutter 数字右对齐，折行行只在首行显示编号（CodeMirror 原生行为，不漂移）。 */

/* 生成卡入稿高亮节奏：3s 内每秒一次明暗呼吸，随后 700ms 淡出。
   呼吸与淡出都在 CSS keyframes（app.css）里，装饰到期直接摘除。 */
const GEN_FLASH_HOLD_MS = 3000;
const GEN_FLASH_FADE_MS = 700;

const proseTheme = EditorView.theme({
  '&': {
    fontSize: '17.5px',
    backgroundColor: 'transparent',
  },
  '.cm-scroller': {
    fontFamily: 'var(--studio-serif)',
    lineHeight: '1.75',
    letterSpacing: '0.01em',
  },
  '.cm-content': {
    padding: '0',
    caretColor: 'var(--color-text-primary)',
    color: 'var(--color-text-primary)',
  },
  '.cm-line': { padding: '0' },
  '&.cm-focused': { outline: 'none' },
  /* drawSelection 接管光标绘制后原生 caret 被隐藏，CM 自绘光标默认黑色，
     深色模式下不可见；只改颜色跟随主文本色，形态保持官方竖线。 */
  '.cm-cursor, .cm-dropCursor': {
    borderLeftColor: 'var(--color-text-primary)',
  },
  '.cm-gutters': {
    backgroundColor: 'transparent',
    border: 'none',
    paddingRight: 'var(--spacing-2)',
  },
  '.cm-lineNumbers .cm-gutterElement': {
    fontFamily: 'var(--font-sans, sans-serif)',
    fontSize: '12px',
    /* 与正文行盒同高（17.5px × 1.75），编号才能对齐整行块高容器的首行。 */
    lineHeight: 'calc(17.5px * 1.75)',
    color: 'var(--color-text-secondary)',
    fontVariantNumeric: 'tabular-nums',
    /* CJK 字形在行盒里天然偏沉，数字往下压 1px 观感更居中。 */
    padding: '1px 0 0',
    minWidth: '28px',
  },
  '.cm-placeholder': { color: 'var(--color-text-disabled)' },
  '.cm-selectionBackground, &.cm-focused .cm-selectionBackground': {
    backgroundColor: 'color-mix(in srgb, var(--color-accent) 30%, transparent) !important',
  },
  '.cm-searchMatch': {
    backgroundColor: 'color-mix(in srgb, var(--color-accent) 30%, transparent)',
  },
  '.cm-searchMatch.cm-searchMatch-selected': {
    backgroundColor: 'color-mix(in srgb, var(--color-accent) 60%, transparent)',
  },
  /* 生成卡入稿高亮：淡青底呼吸闪动，3s 后接棒淡出（keyframes 见 app.css）。 */
  '.cm-gen-flash': {
    backgroundColor: 'var(--color-background-cyan)',
    animation: `gen-flash-breath 1s ease-in-out 3, gen-flash-fade ${GEN_FLASH_FADE_MS}ms ease-in ${GEN_FLASH_HOLD_MS}ms forwards`,
  },
});

type GenFlash = { from: number; to: number } | null;
const setGenFlash = StateEffect.define<GenFlash>();

const genFlashField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(value, tr) {
    let next = value;
    for (const effect of tr.effects) {
      if (effect.is(setGenFlash)) {
        if (!effect.value) {
          next = Decoration.none;
        } else {
          const to = Math.min(effect.value.to, tr.state.doc.length);
          const from = Math.min(effect.value.from, to);
          next = Decoration.set(
            Decoration.mark({ class: 'cm-gen-flash' }).range(from, to),
          );
        }
      }
    }
    if (tr.docChanged) next = next.map(tr.changes);
    return next;
  },
  provide: (field) => EditorView.decorations.from(field),
});

/* 卡片连续入稿时重置上一轮的淡出定时器，避免旧 flash 提前摘除新 flash。 */
let genFlashTimers: number[] = [];

/** EditorView.destroyed 在新版 @codemirror/view 里是内部字段，运行时仍存在，类型上做一次收口。 */
const isViewDestroyed = (view: EditorView) =>
  (view as unknown as { destroyed?: boolean }).destroyed === true;

/** 生成卡入稿后调用：滚动定位到变更段落起始处，淡青底呼吸 3s 后淡出。 */
export function flashGenCard(view: EditorView | null, from: number, to: number) {
  if (!view || isViewDestroyed(view)) return;
  const end = Math.min(to, view.state.doc.length);
  const start = Math.min(from, end);
  for (const timer of genFlashTimers) window.clearTimeout(timer);
  view.dispatch({
    effects: [
      setGenFlash.of({ from: start, to: end }),
      EditorView.scrollIntoView(start, { y: 'start' }),
    ],
  });
  genFlashTimers = [
    window.setTimeout(() => {
      if (!isViewDestroyed(view)) {
        view.dispatch({ effects: setGenFlash.of(null) });
      }
    }, GEN_FLASH_HOLD_MS + GEN_FLASH_FADE_MS),
  ];
}

export interface ProseSelection {
  text: string;
  from: number;
  to: number;
}

export function ProseEditor({
  value,
  onChange,
  onSelectionChange,
  onScroll,
  onBlur,
  readOnly = false,
  placeholder = '',
  viewRef,
}: {
  value: string;
  onChange: (text: string) => void;
  onSelectionChange?: (selection: ProseSelection) => void;
  onScroll?: () => void;
  onBlur?: () => void;
  readOnly?: boolean;
  placeholder?: string;
  /* 父组件用 view 做坐标测量（引用浮层定位）。 */
  viewRef?: RefObject<EditorView | null>;
}) {
  const hostRef = useRef<HTMLDivElement>(null);
  const viewOwnRef = useRef<EditorView | null>(null);
  /* 回调经 ref 转发，EditorView 只建一次，回调更新不重建编辑器。 */
  const onChangeRef = useRef(onChange);
  const onSelectionRef = useRef(onSelectionChange);
  useEffect(() => {
    onChangeRef.current = onChange;
    onSelectionRef.current = onSelectionChange;
  }, [onChange, onSelectionChange]);
  const [readOnlyCompartment] = useState(() => new Compartment());

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;

    const view = new EditorView({
      parent: host,
      state: EditorState.create({
        doc: value,
        extensions: [
          lineNumbers(),
          highlightSpecialChars(),
          history(),
          drawSelection(),
          dropCursor(),
          rectangularSelection(),
          crosshairCursor(),
          search({ top: true }),
          EditorState.allowMultipleSelections.of(true),
          EditorView.lineWrapping,
          cmPlaceholder(placeholder),
          zhPhrases,
          proseTheme,
          genFlashField,
          readOnlyCompartment.of([
            /* editable 的语义是「可编辑」，与 readOnly 相反。 */
            EditorView.editable.of(!readOnly),
            EditorState.readOnly.of(readOnly),
          ]),
          EditorView.updateListener.of((update) => {
            if (update.docChanged) onChangeRef.current(update.state.doc.toString());
            if (update.selectionSet || update.docChanged) {
              const main = update.state.selection.main;
              onSelectionRef.current?.({
                text: update.state.sliceDoc(main.from, main.to),
                from: main.from,
                to: main.to,
              });
            }
            if (update.focusChanged && !update.view.hasFocus) {
              onBlur?.();
            }
          }),
          EditorView.domEventHandlers({
            scroll: () => {
              onScroll?.();
              return false;
            },
          }),
          keymap.of([...searchKeymap, ...historyKeymap, ...defaultKeymap]),
        ],
      }),
    });
    viewOwnRef.current = view;
    if (viewRef) viewRef.current = view;
    return () => {
      viewOwnRef.current = null;
      if (viewRef) viewRef.current = null;
      for (const timer of genFlashTimers) window.clearTimeout(timer);
      genFlashTimers = [];
      view.destroy();
    };
    // EditorView 只随挂载建立一次；value/readOnly 等变化走下面的 effect。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  /* 外部值变化（AI 入稿/换章）同步进编辑器，保留撤销历史。 */
  useEffect(() => {
    const view = viewOwnRef.current;
    if (!view) return;
    const current = view.state.doc.toString();
    if (current !== value) {
      view.dispatch({
        changes: { from: 0, to: view.state.doc.length, insert: value },
      });
    }
  }, [value]);

  /* 只读状态切换（AI 写作时编辑器锁定）。 */
  useEffect(() => {
    viewOwnRef.current?.dispatch({
      effects: readOnlyCompartment.reconfigure([
        EditorView.editable.of(!readOnly),
        EditorState.readOnly.of(readOnly),
      ]),
    });
  }, [readOnly, readOnlyCompartment]);

  return <div className="prose-cm" ref={hostRef} />;
}
