//! 前后端共用的数据传输对象。
//!
//! 命名约定：Rust 用 snake_case，序列化统一 camelCase，前端直接消费。

use serde::{Deserialize, Serialize};

fn default_kind() -> String {
    "openai-compatible".to_string()
}

fn default_context_window() -> i64 {
    32_000
}

fn default_temperature() -> f64 {
    0.7
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderDto {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub base_url: String,
    pub has_api_key: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInput {
    /// 为空表示新建。
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default = "default_kind")]
    pub kind: String,
    pub base_url: String,
    /// 新建或轮换 Key 时传入；为空表示不动已有 Key。
    #[serde(default)]
    pub api_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDto {
    pub id: String,
    pub provider_id: String,
    pub name: String,
    pub display_name: String,
    pub context_window: i64,
    pub temperature: f64,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInput {
    #[serde(default)]
    pub id: Option<String>,
    pub provider_id: String,
    pub name: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default = "default_context_window")]
    pub context_window: i64,
    #[serde(default = "default_temperature")]
    pub temperature: f64,
    #[serde(default)]
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderWithModels {
    pub provider: ProviderDto,
    pub models: Vec<ModelDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookDto {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub synopsis: Option<String>,
    pub status: String,
    pub chapter_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookInput {
    #[serde(default)]
    pub id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub synopsis: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterDto {
    pub id: String,
    pub book_id: String,
    pub title: String,
    pub order_index: i64,
    pub content: String,
    pub word_count: i64,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

/// 章节增量更新：空字段表示不改。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterUpdate {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
}

/// 供应商 `/models` 接口返回的一行。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteModelDto {
    pub id: String,
    pub owned_by: Option<String>,
}

/// 对话页签的动作：自由对话与快捷动作，外加搭设（冷启动整理世界观）与提取。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GenerationAction {
    #[default]
    Chat,
    /// 结合已有正文自然续写。
    Continue,
    /// 检查一致性。
    Consistency,
    /// 润色选中片段或正文尾部。
    Polish,
    /// 搭设：把作者贴入的世界观描述拆成设定集提案。
    Setup,
    /// 全能：装配全部工具（续写/改写卡 + 提案 + 设定集与正文只读查询）。
    Omni,
}

impl GenerationAction {
    pub fn as_str(self) -> &'static str {
        match self {
            GenerationAction::Chat => "chat",
            GenerationAction::Continue => "continue",
            GenerationAction::Consistency => "consistency",
            GenerationAction::Polish => "polish",
            GenerationAction::Setup => "setup",
            GenerationAction::Omni => "omni",
        }
    }
}

/// 管线模型槽位：不同职能的管线各自配置默认模型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelSlot {
    /// 讨论：chat / setup / consistency。
    Discuss,
    /// 码字：continue / polish。
    Write,
    /// 设定自动提取。
    Extract,
    /// 全能：所有工具的对话模式。
    Omni,
}

impl ModelSlot {
    pub fn as_str(self) -> &'static str {
        match self {
            ModelSlot::Discuss => "discuss",
            ModelSlot::Write => "write",
            ModelSlot::Extract => "extract",
            ModelSlot::Omni => "omni",
        }
    }

    pub fn settings_key(self) -> String {
        format!("default_model.{}", self.as_str())
    }

    /// 生成动作归入管线槽位。
    pub fn for_action(action: GenerationAction) -> Self {
        match action {
            GenerationAction::Chat | GenerationAction::Setup | GenerationAction::Consistency => {
                ModelSlot::Discuss
            }
            GenerationAction::Continue | GenerationAction::Polish => ModelSlot::Write,
            GenerationAction::Omni => ModelSlot::Omni,
        }
    }
}

/// 四条管线的默认模型配置（model_id，null = 未配置，走全局默认）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPreferencesDto {
    pub discuss: Option<String>,
    pub write: Option<String>,
    pub extract: Option<String>,
    pub omni: Option<String>,
}

/// 对话历史里的一轮，供后续追问带上上下文。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTurnDto {
    /// `user` 或 `assistant`。
    pub role: String,
    pub content: String,
}

/// 右栏生成请求。`chapterContent` 允许传前端未落库的正文，保证续写基于最新内容。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerationRequest {
    #[serde(default)]
    pub model_id: Option<String>,
    pub book_id: String,
    pub chapter_id: String,
    #[serde(default)]
    pub action: GenerationAction,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub selection: Option<String>,
    #[serde(default)]
    pub chapter_content: Option<String>,
    #[serde(default)]
    pub history: Vec<ChatTurnDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerationResult {
    pub content: String,
    pub model: String,
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub elapsed_ms: u64,
    pub usage_id: String,
    /// 用户主动中断时为 true，`content` 是已经流出的部分。
    pub cancelled: bool,
    /// react 工具轮次耗尽被截断：前端据此展示「轮次耗尽」提示与继续按钮。
    #[serde(default)]
    pub exhausted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageDto {
    pub id: String,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub model_name: String,
    pub book_id: Option<String>,
    pub chapter_id: Option<String>,
    pub action: String,
    /// `ok` / `cancelled` / `error`。
    pub status: String,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
    pub created_at: String,
}

// ---------- 设定集 ----------

pub const ENTITY_CATEGORIES: &[&str] = &["character", "faction", "location", "item", "creature", "concept"];
pub const ENTITY_STATUSES: &[&str] = &["active", "dead", "destroyed", "archived"];
pub const ENTRY_KINDS: &[&str] = &["profile", "rule", "style", "note"];
pub const RELATION_KINDS: &[&str] = &["kinship", "belonging", "alliance", "hostile", "social"];
pub const EVENT_KINDS: &[&str] = &["found", "fall", "death", "join", "leave", "breakthrough", "custom"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexEntityDto {
    pub id: String,
    pub book_id: String,
    pub category: String,
    pub name: String,
    pub aliases: Vec<String>,
    pub summary: String,
    pub status: String,
    pub is_pinned: bool,
    pub source: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexEntityInput {
    #[serde(default)]
    pub id: Option<String>,
    pub category: String,
    pub name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub is_pinned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexEntryDto {
    pub id: String,
    pub book_id: String,
    pub entity_id: Option<String>,
    pub kind: String,
    pub title: String,
    pub content: String,
    pub is_pinned: bool,
    /// 起始生效章号（含），0 = 从头生效。
    pub from_chapter: i64,
    /// 最后生效章号（含）；NULL = 一直生效。
    pub to_chapter: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexEntryInput {
    #[serde(default)]
    pub id: Option<String>,
    /// NULL 表示全书级条目（规则/文风）。
    #[serde(default)]
    pub entity_id: Option<String>,
    #[serde(default = "default_entry_kind")]
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub is_pinned: bool,
    /// 起始生效章号（含），缺省 0 = 从头生效。
    #[serde(default)]
    pub from_chapter: Option<i64>,
    /// 最后生效章号（含），缺省不设过期。
    #[serde(default)]
    pub to_chapter: Option<i64>,
}

fn default_entry_kind() -> String {
    "profile".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexRelationDto {
    pub id: String,
    pub book_id: String,
    pub from_id: String,
    pub to_id: String,
    /// 冗余实体名，前端免二次查询。
    pub from_name: String,
    pub to_name: String,
    pub relation: String,
    pub kind: String,
    pub note: String,
    pub from_chapter: i64,
    pub to_chapter: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexRelationInput {
    #[serde(default)]
    pub id: Option<String>,
    pub from_id: String,
    pub to_id: String,
    pub relation: String,
    #[serde(default = "default_relation_kind")]
    pub kind: String,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub from_chapter: Option<i64>,
}

fn default_relation_kind() -> String {
    "social".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexEventDto {
    pub id: String,
    pub book_id: String,
    pub entity_id: String,
    pub entity_name: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    /// NULL = 开篇前历史。
    pub chapter_index: Option<i64>,
    pub story_time: String,
    pub importance: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexEventInput {
    #[serde(default)]
    pub id: Option<String>,
    pub entity_id: String,
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub detail: Option<String>,
    #[serde(default)]
    pub chapter_index: Option<i64>,
    #[serde(default)]
    pub story_time: Option<String>,
    #[serde(default)]
    pub importance: Option<i64>,
}

/// 注入/预览用的实体整包：summary + 条目 + 当前有效关系 + 近事。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexBundle {
    pub entity: CodexEntityDto,
    pub entries: Vec<CodexEntryDto>,
    pub relations: Vec<CodexRelationDto>,
    pub events: Vec<CodexEventDto>,
}

/// 提案载荷：AI 一律用实体名引用，物化时解析为 id。
/// 线上格式统一 camelCase（与前端 TS 类型一致）；alias 兼容库里已存的
/// snake_case 旧数据与 AI 沿用旧示例的输出。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum CodexProposalPayload {
    Entity {
        category: String,
        name: String,
        #[serde(default)]
        aliases: Vec<String>,
        #[serde(default)]
        summary: String,
    },
    Entry {
        #[serde(alias = "entity_name")]
        entity_name: String,
        #[serde(default)]
        kind: String,
        title: String,
        #[serde(default)]
        content: String,
        /// 起始生效章号（含），缺省 0；> 0 时物化会自动关闭同名旧行。
        #[serde(default, alias = "from_chapter")]
        from_chapter: i64,
    },
    /// 过期既有条目：把实体名 + 标题定位的未关闭条目关到 to_chapter（含）。
    EntryClose {
        #[serde(alias = "entity_name")]
        entity_name: String,
        title: String,
        /// 条目最后生效的章号（含），如主角第 12 章毕业则传 11。
        #[serde(alias = "to_chapter")]
        to_chapter: i64,
    },
    Relation {
        #[serde(alias = "from_name")]
        from_name: String,
        #[serde(alias = "to_name")]
        to_name: String,
        relation: String,
        #[serde(default)]
        kind: String,
        #[serde(default)]
        note: String,
        #[serde(
            default = "default_relation_from_chapter",
            alias = "from_chapter"
        )]
        from_chapter: i64,
    },
    Event {
        #[serde(alias = "entity_name")]
        entity_name: String,
        kind: String,
        title: String,
        #[serde(default)]
        detail: String,
        #[serde(default, alias = "chapter_index")]
        chapter_index: Option<i64>,
        #[serde(default, alias = "story_time")]
        story_time: String,
    },
    /// 编辑既有设定：按名称定位，只更新给出的字段（None = 保持不变）。
    EntityEdit {
        name: String,
        #[serde(default, alias = "new_name")]
        new_name: Option<String>,
        #[serde(default)]
        category: Option<String>,
        #[serde(default)]
        aliases: Option<Vec<String>>,
        #[serde(default)]
        summary: Option<String>,
    },
    /// 删除实体：条目/关系/事件随外键级联删除。
    EntityDelete {
        name: String,
    },
    EntryEdit {
        #[serde(alias = "entity_name")]
        entity_name: String,
        /// 定位：实体下未过期的同名条目。
        title: String,
        #[serde(default, alias = "new_title")]
        new_title: Option<String>,
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        content: Option<String>,
    },
    EntryDelete {
        #[serde(alias = "entity_name")]
        entity_name: String,
        title: String,
    },
    RelationEdit {
        #[serde(alias = "from_name")]
        from_name: String,
        #[serde(alias = "to_name")]
        to_name: String,
        /// 定位：两实体间当前有效的同名关系。
        relation: String,
        #[serde(default, alias = "new_relation")]
        new_relation: Option<String>,
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        note: Option<String>,
    },
    RelationDelete {
        #[serde(alias = "from_name")]
        from_name: String,
        #[serde(alias = "to_name")]
        to_name: String,
        relation: String,
    },
    EventEdit {
        #[serde(alias = "entity_name")]
        entity_name: String,
        /// 定位：实体下的同名事件。
        title: String,
        #[serde(default, alias = "new_title")]
        new_title: Option<String>,
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        detail: Option<String>,
        #[serde(default, alias = "chapter_index")]
        chapter_index: Option<Option<i64>>,
        #[serde(default, alias = "story_time")]
        story_time: Option<String>,
    },
    EventDelete {
        #[serde(alias = "entity_name")]
        entity_name: String,
        title: String,
    },
}

fn default_relation_from_chapter() -> i64 {
    0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexProposalDto {
    pub id: String,
    pub book_id: String,
    pub payload: CodexProposalPayload,
    pub evidence: String,
    /// 别名去重命中的已有实体 id。
    pub duplicate_of: Option<String>,
    pub status: String,
    pub source: String,
    pub created_at: String,
    pub updated_at: String,
}

/// 提案确认入参：patch 允许确认前改字段（按 payload 类型给同构 JSON）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexProposalDecision {
    pub confirmed: bool,
    #[serde(default)]
    pub patch: Option<CodexProposalPayload>,
}

/// 右栏「注入预览」：本章将被注入的实体整包 + 最终拼出的文本块。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexPreviewDto {
    pub bundles: Vec<CodexBundle>,
    pub block: String,
}
