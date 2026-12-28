import {markdownSoftBreaksPlugin} from '@astryxdesign/core/Markdown/plugins';

/** 聊天/卡片 Markdown 统一插件：软换行（单个 \n）渲染为硬换行 <br>，
    避免 CommonMark 把软换行折叠成空格导致气泡里文本挤在一起。 */
export const chatMarkdownPlugins = [markdownSoftBreaksPlugin] as const;

/** 聊天/卡片展示的 Markdown 预处理：把模型漏出的字面 \n 转义序列解码成真实换行。 */
export function normalizeMarkdown(text: string): string {
  return text.replace(/\\r/g, '').replace(/\\n/g, '\n');
}
