/** 取 textarea 内第 index 个字符处的视觉坐标（相对 textarea 内容区左上角）。
    原生 textarea 的选区拿不到 DOM Range，用同排版镜像 div + 游标 span 测量：
    镜像装到 index 为止的文本，span 的 offsetTop/offsetLeft 即坐标。 */
export function caretRect(
  textarea: HTMLTextAreaElement,
  index: number,
): { top: number; left: number } {
  const style = getComputedStyle(textarea);
  const mirror = document.createElement('div');
  // 影响换行与行高的排版属性全部照抄，保证镜像与正文逐行一致。
  for (const prop of [
    'fontFamily',
    'fontSize',
    'fontWeight',
    'fontStyle',
    'letterSpacing',
    'lineHeight',
    'textIndent',
    'paddingTop',
    'paddingRight',
    'paddingBottom',
    'paddingLeft',
    'boxSizing',
  ] as const) {
    mirror.style[prop] = style[prop];
  }
  mirror.style.position = 'absolute';
  mirror.style.visibility = 'hidden';
  mirror.style.whiteSpace = 'pre-wrap';
  mirror.style.wordWrap = 'break-word';
  mirror.style.width = `${textarea.clientWidth}px`;
  mirror.textContent = textarea.value.slice(0, index);
  const marker = document.createElement('span');
  marker.textContent = textarea.value.slice(index) || '.';
  mirror.appendChild(marker);
  document.body.appendChild(mirror);
  const rect = { top: marker.offsetTop, left: marker.offsetLeft };
  document.body.removeChild(mirror);
  return rect;
}
