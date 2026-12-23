/**
 * Provider 预设清单（参照 fac-data 的 BYOK 预设做法，底层 genai）。
 * preset.namespace 即后端 provider.kind（genai 命名空间），协议适配全部下沉
 * genai：Anthropic / Gemini 走原生协议，其余走各自 OpenAI 兼容实现；
 * 未提供官方默认端点的预设（custom）需要用户填 Base URL。
 */

export interface ProviderPreset {
  /** 稳定标识（仅用于前端状态与回显，不出端） */
  id: string;
  /** 下拉显示名 */
  label: string;
  /** 一句话说明（下拉选项描述） */
  hint: string;
  /** genai 命名空间，即 provider.kind（如 deepseek / anthropic / zai_coding） */
  namespace: string;
  /** 预填供应商名称；custom 留空让用户自己填 */
  name: string;
  /** 是否需要自定义端点输入框（其余用 genai 适配器默认端点） */
  needsBaseUrl: boolean;
  /** Key 获取入口提示；null = 无需 Key（本地 Ollama / 自定义） */
  apiKeyHint: string | null;
}

/** 顺序即下拉顺序（国内常用在前） */
export const PROVIDER_PRESETS: ProviderPreset[] = [
  {
    id: 'zai-coding',
    label: '智谱 GLM Coding Plan',
    hint: '智谱官方编码套餐（z.ai）。填 API Key 即用，无需配置端点。',
    namespace: 'zai_coding',
    name: '智谱 GLM Coding Plan',
    needsBaseUrl: false,
    apiKeyHint: 'z.ai',
  },
  {
    id: 'zai',
    label: '智谱 GLM 开放平台',
    hint: 'z.ai 开放平台普通 API Key。',
    namespace: 'zai',
    name: '智谱 GLM',
    needsBaseUrl: false,
    apiKeyHint: 'open.bigmodel.cn',
  },
  {
    id: 'deepseek',
    label: 'DeepSeek',
    hint: 'DeepSeek 官方 API，填 Key 即用。',
    namespace: 'deepseek',
    name: 'DeepSeek',
    needsBaseUrl: false,
    apiKeyHint: 'platform.deepseek.com',
  },
  {
    id: 'moonshot',
    label: 'Moonshot Kimi',
    hint: '月之暗面 Kimi 开放平台。',
    namespace: 'moonshot',
    name: 'Moonshot Kimi',
    needsBaseUrl: false,
    apiKeyHint: 'platform.moonshot.cn',
  },
  {
    id: 'openai',
    label: 'OpenAI',
    hint: 'OpenAI 官方 API（gpt 系列模型）。',
    namespace: 'openai',
    name: 'OpenAI',
    needsBaseUrl: false,
    apiKeyHint: 'platform.openai.com',
  },
  {
    id: 'anthropic',
    label: 'Anthropic',
    hint: 'Claude 系列模型，genai 原生协议适配。',
    namespace: 'anthropic',
    name: 'Anthropic',
    needsBaseUrl: false,
    apiKeyHint: 'console.anthropic.com',
  },
  {
    id: 'gemini',
    label: 'Google Gemini',
    hint: 'Gemini 系列模型，genai 原生协议适配。',
    namespace: 'gemini',
    name: 'Google Gemini',
    needsBaseUrl: false,
    apiKeyHint: 'aistudio.google.com',
  },
  {
    id: 'groq',
    label: 'Groq',
    hint: 'Groq 推理平台（Llama / OpenAI 系开源模型）。',
    namespace: 'groq',
    name: 'Groq',
    needsBaseUrl: false,
    apiKeyHint: 'console.groq.com',
  },
  {
    id: 'xai',
    label: 'xAI',
    hint: 'Grok 系列模型。',
    namespace: 'xai',
    name: 'xAI',
    needsBaseUrl: false,
    apiKeyHint: 'console.x.ai',
  },
  {
    id: 'ollama',
    label: '本地 Ollama',
    hint: '本机已运行 Ollama 时零配置可用，无需 API Key。',
    namespace: 'ollama',
    name: '本地 Ollama',
    needsBaseUrl: false,
    apiKeyHint: null,
  },
  {
    id: 'custom',
    label: '自定义 OpenAI 兼容端点',
    hint: '中转站、自建网关等任何 OpenAI 兼容服务，手动填端点。',
    namespace: 'openai',
    name: '',
    needsBaseUrl: true,
    apiKeyHint: null,
  },
];

/** 按 id 取预设；未知 id 回退 custom */
export function getPreset(id: string): ProviderPreset {
  return (
    PROVIDER_PRESETS.find((p) => p.id === id) ??
    PROVIDER_PRESETS[PROVIDER_PRESETS.length - 1]
  );
}
