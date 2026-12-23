/** 聊天/卡片展示的 Markdown 预处理：
    1) 字面 \n 转义序列（模型漏出的）解码成真实换行；
    2) 单个换行升级为硬换行——CommonMark 把软换行渲染成空格，
       聊天气泡里必须可见换行；表格行、列表行行尾加空格无副作用。 */
export function normalizeMarkdown(text: string): string {
  return text
    .replace(/\\r/g, '')
    .replace(/\\n/g, '\n')
    .replace(/([^\n])\n(?!\n)/g, '$1  \n');
}
