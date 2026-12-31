//! 前后端共用的数据传输对象。
//!
//! 命名约定：Rust 用 snake_case，序列化统一 camelCase，前端直接消费。

use serde::{Deserialize, Serialize};
use serde_json::Value;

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
pub struct SearchSettingsDto {
    /// 博查 API Key 是否已配置（决定 web_search 工具是否装配）。
    pub has_api_key: bool,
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

/// 书级讨论草稿。标题独立成列，空标题时前端显示「未命名草稿」。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftDto {
    pub id: String,
    pub book_id: String,
    pub title: String,
    pub content: String,
    pub created_at: String,
    pub updated_at: String,
}

/// 草稿增量更新：content 为空串表示清空草稿，None 表示不改。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftUpdate {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
}

/// AI 对话会话：每本书每章一份现用会话（archived_at 为 NULL），新会话时旧会话整体归档。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSessionDto {
    pub id: String,
    pub book_id: String,
    pub chapter_id: String,
    pub archived_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// 落库的对话消息：cards/steps/draftQuotes 等扩展字段整体进 payload JSON，不拆字段。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessageDto {
    pub id: String,
    pub session_id: String,
    pub role: String,
    pub content: String,
    #[serde(default)]
    pub payload: Value,
    pub created_at: String,
    pub updated_at: String,
}

/// 对话消息保存入参：payload 携带除 id/role/content 外的全部消息字段。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessageInput {
    pub id: String,
    pub role: String,
    pub content: String,
    #[serde(default)]
    pub payload: Value,
}

/// 供应商 `/models` 接口返回的一行。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteModelDto {
    pub id: String,
    pub owned_by: Option<String>,
}

/// 管线模型槽位：不同职能的管线各自配置默认模型。
/// 讨论承载全部对话（含改写卡）；码字与提取分别服务流水线出文与自动提取。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelSlot {
    /// 讨论：聊天面板与流水线的梗概、审核、全托自选。
    Discuss,
    /// 码字：流水线出文与修订。
    Write,
    /// 设定自动提取。
    Extract,
}

impl ModelSlot {
    pub fn as_str(self) -> &'static str {
        match self {
            ModelSlot::Discuss => "discuss",
            ModelSlot::Write => "write",
            ModelSlot::Extract => "extract",
        }
    }

    pub fn settings_key(self) -> String {
        format!("default_model.{}", self.as_str())
    }
}

/// 管线的默认模型配置（model_id，null = 未配置，走全局默认）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPreferencesDto {
    pub discuss: Option<String>,
    pub write: Option<String>,
    pub extract: Option<String>,
}

/// 对话历史里的一轮，供后续追问带上上下文。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTurnDto {
    /// `user` 或 `assistant`。
    pub role: String,
    pub content: String,
}

/// 分段清单项：偷懒模式 plan_segments 的每段目标（index 从 1 连续编号）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SegmentPlanItem {
    pub index: u32,
    pub goal: String,
    #[serde(default)]
    pub is_closing: bool,
}

/// 已生成的段落文本（前端随请求带回，后端不落库）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SegmentDraftItem {
    pub index: u32,
    pub text: String,
}

/// 偷懒模式分段会话状态：由前端每轮请求带入，后端无状态不建表；
/// 持久化形式是消息内的合并卡（kind = segment）。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SegmentSessionState {
    /// 会话 ID：多轮共用，也是合并卡的 cardId。
    #[serde(default)]
    pub session_id: Option<String>,
    /// 分段清单（排段轮为空）。
    #[serde(default)]
    pub plan: Vec<SegmentPlanItem>,
    /// 已生成未插入的段落文本。
    #[serde(default)]
    pub segments: Vec<SegmentDraftItem>,
    /// 本轮要写的段 index；None 表示本轮是排段轮（plan_segments）。
    #[serde(default)]
    pub write_index: Option<u32>,
}

/// 右栏生成请求。`chapterContent` 允许传前端未落库的正文，保证引用基于最新内容。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerationRequest {
    #[serde(default)]
    pub model_id: Option<String>,
    pub book_id: String,
    pub chapter_id: String,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub chapter_content: Option<String>,
    #[serde(default)]
    pub history: Vec<ChatTurnDto>,
    /// 思考档位：None 跟随模型默认；"off"/"low"/"medium"/"high" 由前端选择，
    /// 经 genai reasoning_effort 与 extra_body(thinking) 双通道下发。
    #[serde(default)]
    pub thinking_effort: Option<String>,
    /// 生成动作：缺省为讨论；"daily"/"lazy"/"auto" 是写作三档，差异见各档
    /// system 与工具装配（lazy = 分段接力）。
    #[serde(default)]
    pub action: Option<String>,
    /// 偷懒模式的分段会话状态：前端每轮带入，仅 action = "lazy" 时有意义。
    #[serde(default)]
    pub segment_session: Option<SegmentSessionState>,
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
    /// 一句话简介（不超过 100 字）。
    pub summary: String,
    pub status: String,
    pub is_pinned: bool,
    pub source: String,
    /// 人物/组织小传。
    pub bio: String,
    pub image_ref: Option<String>,
    pub prototype: String,
    pub faction_id: Option<String>,
    /// 锁定字段的 JSON 数组（原文 JSON，前端自行解析）。
    pub locked_fields: String,
    pub last_chapter: Option<i64>,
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
    #[serde(default)]
    pub bio: Option<String>,
    #[serde(default)]
    pub image_ref: Option<String>,
    #[serde(default)]
    pub prototype: Option<String>,
    #[serde(default)]
    pub faction_id: Option<String>,
    #[serde(default)]
    pub locked_fields: Option<Vec<String>>,
    #[serde(default)]
    pub last_chapter: Option<i64>,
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
    /// 起始生效章节 id（含），NULL = 从头生效。
    pub from_chapter_id: Option<String>,
    /// 最后生效章节 id（含）；NULL = 一直生效。
    pub to_chapter_id: Option<String>,
    pub is_secret: bool,
    pub evidence: String,
    pub locked: bool,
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
    /// 章节区间（章节 id 口径）：给了 from 时覆盖旧章号。
    #[serde(default)]
    pub from_chapter_id: Option<String>,
    #[serde(default)]
    pub to_chapter_id: Option<String>,
    #[serde(default)]
    pub is_secret: bool,
    /// 锁定开关（None = 保持不变）；锁定的关系不能被提案修改或删除。
    #[serde(default)]
    pub locked: Option<bool>,
    #[serde(default)]
    pub evidence: Option<String>,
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
        /// 人物/组织小传。
        #[serde(default)]
        bio: String,
        /// 来源章号（抽取提案带当前章号）：物化时 first_chapter / last_chapter 记为该章顺序号。
        #[serde(default)]
        chapter: i64,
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
        #[serde(default)]
        is_secret: bool,
        /// 原文依据，物化时写进关系的 evidence 列。
        #[serde(default)]
        evidence: String,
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
    /// 新增原子事实：entity_name 为空表示全书级事实；from_chapter 为章号，
    /// 物化时按该书章节顺序换算成章节 id。
    Fact {
        #[serde(default, alias = "entity_name")]
        entity_name: String,
        #[serde(default)]
        text: String,
        #[serde(default)]
        facet: String,
        /// 同类替换分组；为空不替换。
        #[serde(default)]
        slot: Option<String>,
        #[serde(default, alias = "from_chapter")]
        from_chapter: i64,
        #[serde(default)]
        evidence: String,
    },
    /// 关闭既有事实：实体 + 文本定位未关闭的事实，关到 to_chapter（含，章号）。
    FactClose {
        #[serde(default, alias = "entity_name")]
        entity_name: String,
        #[serde(default)]
        text: String,
        #[serde(default, alias = "to_chapter")]
        to_chapter: i64,
        #[serde(default)]
        evidence: String,
    },
    /// 状态推进：同实体同 key 的旧记录由物化自动关闭。
    State {
        #[serde(default, alias = "entity_name")]
        entity_name: String,
        #[serde(default)]
        key: String,
        #[serde(default)]
        value: String,
        #[serde(default, alias = "from_chapter")]
        from_chapter: i64,
        #[serde(default)]
        evidence: String,
    },
    /// 新建剧情线：parties 是实体名列表，物化时解析为 id（匹配不上的丢弃）。
    Thread {
        #[serde(default)]
        kind: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        summary: String,
        #[serde(default)]
        parties: Vec<String>,
        #[serde(default, alias = "planted_chapter")]
        planted_chapter: i64,
        #[serde(default)]
        evidence: String,
    },
    /// 剧情线推进：按标题定位线，追加一拍并更新最近推进章与状态。
    ThreadBeat {
        #[serde(default)]
        title: String,
        /// 推进发生的章号。
        #[serde(default)]
        chapter: i64,
        #[serde(default)]
        note: String,
        #[serde(default)]
        evidence: String,
    },
    /// 章摘要（含情绪落点与本章触及的剧情线标题，物化时解析为 id）。
    Summary {
        /// 摘要所属的章号。
        #[serde(default)]
        chapter: i64,
        #[serde(default)]
        summary: String,
        #[serde(default, alias = "ending_mood")]
        ending_mood: String,
        #[serde(default, alias = "threads_touched")]
        threads_touched: Vec<String>,
        #[serde(default)]
        evidence: String,
    },
    /// 时间线（每章一行）：故事内时间、事件列表与不可逆变化。
    Timeline {
        /// 时间线所属的章号。
        #[serde(default)]
        chapter: i64,
        #[serde(default, alias = "story_time")]
        story_time: String,
        #[serde(default)]
        events: Vec<String>,
        /// 不可逆变化。
        #[serde(default)]
        outcome: String,
        #[serde(default)]
        evidence: String,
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

/// 定稿抽取结果：新增类直接入账（收件箱），例外三类留在待确认队列。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExtractResultDto {
    pub pending: Vec<CodexProposalDto>,
    /// 自动入账条数（收件箱记录）。
    pub posted: usize,
    /// 原句核对 / 去重 / 屏蔽丢弃的条数。
    pub dropped: usize,
}

/// 收件箱单条入账记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexLedgerEntryDto {
    pub id: String,
    pub chapter_id: Option<String>,
    pub kind: String,
    pub summary: String,
    /// 提案载荷里的原句（evidence），收件箱展示用。
    pub evidence: String,
    pub status: String,
    pub created_at: String,
}

/// 收件箱按章分组：超过 10 章未处理标记 stale（待查），不阻塞续写。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexInboxGroupDto {
    pub chapter_id: String,
    pub chapter_no: i64,
    pub stale: bool,
    pub entries: Vec<CodexLedgerEntryDto>,
}

/// 一章的维护耗时分项（08 阶段主指标 1：每章维护分钟数）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexMaintenanceRowDto {
    pub chapter_id: String,
    pub chapter_no: i64,
    pub proposal_secs: i64,
    pub plan_secs: i64,
    pub timeline_secs: i64,
    pub style_secs: i64,
    pub total_secs: i64,
}

/// 设定集实测指标（08 阶段）：主指标埋点聚合 + 次指标统计。
/// auto_post_rate = 自动入账条数 / 抽取总条数；undo_rate = 撤销条数 / 自动入账条数；
/// inbox_backlog = 收件箱未处理条数。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexMetricsDto {
    pub posted_total: i64,
    pub undone_total: i64,
    pub pending_extract: i64,
    pub auto_post_rate: f64,
    pub undo_rate: f64,
    pub inbox_backlog: i64,
    pub maintenance: Vec<CodexMaintenanceRowDto>,
}

// ---------- 账本（0007）----------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexAliasDto {
    pub id: String,
    pub book_id: String,
    pub entity_id: String,
    pub alias: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexAliasInput {
    #[serde(default)]
    pub id: Option<String>,
    pub entity_id: String,
    pub alias: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexFactDto {
    pub id: String,
    pub book_id: String,
    /// NULL = 全书级事实。
    pub entity_id: Option<String>,
    pub text: String,
    pub facet: String,
    /// 同类替换分组；NULL 不替换。
    pub slot: Option<String>,
    /// JSON 或 NULL（原文 JSON）。
    pub limits: Option<String>,
    pub from_chapter_id: Option<String>,
    pub to_chapter_id: Option<String>,
    pub source_chapter_id: Option<String>,
    pub evidence: String,
    pub origin: String,
    pub locked: bool,
    pub is_pinned: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexFactInput {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub entity_id: Option<String>,
    pub text: String,
    #[serde(default = "default_fact_facet")]
    pub facet: String,
    #[serde(default)]
    pub slot: Option<String>,
    #[serde(default)]
    pub limits: Option<String>,
    #[serde(default)]
    pub from_chapter_id: Option<String>,
    #[serde(default)]
    pub to_chapter_id: Option<String>,
    #[serde(default)]
    pub evidence: Option<String>,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub is_pinned: bool,
}

fn default_fact_facet() -> String {
    "detail".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexStateDto {
    pub id: String,
    pub book_id: String,
    pub entity_id: String,
    pub key: String,
    pub value: String,
    pub from_chapter_id: Option<String>,
    pub to_chapter_id: Option<String>,
    pub evidence: String,
    pub origin: String,
    pub locked: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexStateInput {
    #[serde(default)]
    pub id: Option<String>,
    pub entity_id: String,
    pub key: String,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub from_chapter_id: Option<String>,
    #[serde(default)]
    pub to_chapter_id: Option<String>,
    #[serde(default)]
    pub evidence: Option<String>,
    #[serde(default)]
    pub locked: bool,
}

/// 剧情线上的一拍：章 id + 一句话推进记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexThreadBeat {
    pub chapter_id: Option<String>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexThreadDto {
    pub id: String,
    pub book_id: String,
    pub kind: String,
    pub title: String,
    pub summary: String,
    pub parties: Vec<String>,
    pub planted_chapter_id: Option<String>,
    /// 唯一排期字段；NULL = 不排期，只做长期未推进提示。
    pub due_chapter_id: Option<String>,
    pub status: String,
    pub last_beat_chapter_id: Option<String>,
    pub delivered_chapter_id: Option<String>,
    pub beats: Vec<CodexThreadBeat>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexThreadInput {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default = "default_thread_kind")]
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub parties: Option<Vec<String>>,
    #[serde(default)]
    pub planted_chapter_id: Option<String>,
    #[serde(default)]
    pub due_chapter_id: Option<String>,
    #[serde(default = "default_thread_status")]
    pub status: String,
    #[serde(default)]
    pub last_beat_chapter_id: Option<String>,
    #[serde(default)]
    pub delivered_chapter_id: Option<String>,
    #[serde(default)]
    pub beats: Option<Vec<CodexThreadBeat>>,
}

fn default_thread_kind() -> String {
    "hook".to_string()
}

fn default_thread_status() -> String {
    "open".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexTimelineDto {
    /// 对应章节；预埋行（章节尚不存在）为 None。
    pub chapter_id: Option<String>,
    pub book_id: String,
    /// 章号（从 1 起）。
    pub chapter_no: i64,
    pub story_time: String,
    /// JSON 数组原文（事件项结构沿用旧事件字段）。
    pub events: String,
    pub outcome: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexTimelineInput {
    /// 对应章节 id；预埋行（章节尚不存在）传 None 并给 chapter_no。
    #[serde(default)]
    pub chapter_id: Option<String>,
    /// 预埋行的章号；有 chapter_id 时忽略。
    #[serde(default)]
    pub chapter_no: Option<i64>,
    #[serde(default)]
    pub story_time: Option<String>,
    /// JSON 数组原文；为空表示清空或保持（由调用方决定）。
    #[serde(default)]
    pub events: Option<String>,
    #[serde(default)]
    pub outcome: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexKnowledgeDto {
    pub id: String,
    pub book_id: String,
    pub knower_id: String,
    pub target_type: String,
    pub target_id: String,
    pub learned_chapter_id: Option<String>,
    pub how: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexKnowledgeInput {
    #[serde(default)]
    pub id: Option<String>,
    pub knower_id: String,
    pub target_type: String,
    pub target_id: String,
    #[serde(default)]
    pub learned_chapter_id: Option<String>,
    #[serde(default = "default_knowledge_how")]
    pub how: String,
}

fn default_knowledge_how() -> String {
    "seen".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexChapterSummaryDto {
    pub chapter_id: String,
    pub book_id: String,
    pub summary: String,
    pub ending_mood: String,
    pub threads_touched: Vec<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexChapterSummaryInput {
    pub chapter_id: String,
    pub summary: String,
    #[serde(default)]
    pub ending_mood: Option<String>,
    #[serde(default)]
    pub threads_touched: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexVolumePlanDto {
    pub id: String,
    pub book_id: String,
    pub title: String,
    pub from_chapter_id: Option<String>,
    pub to_chapter_id: Option<String>,
    pub goal: String,
    pub planned_ending: String,
    pub tone: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexVolumePlanInput {
    #[serde(default)]
    pub id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub from_chapter_id: Option<String>,
    #[serde(default)]
    pub to_chapter_id: Option<String>,
    #[serde(default)]
    pub goal: Option<String>,
    #[serde(default)]
    pub planned_ending: Option<String>,
    #[serde(default)]
    pub tone: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexChapterPlanDto {
    pub chapter_id: String,
    pub book_id: String,
    pub intent: String,
    pub goal: String,
    pub cast: Vec<String>,
    pub location_id: Option<String>,
    pub threads: Vec<String>,
    pub ending_mood: String,
    /// 写前检查结果（JSON 数组原文）。
    pub conflicts: String,
    pub beats: Vec<crate::store::codex::plan::Beat>,
    pub constraints: Vec<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexChapterPlanInput {
    pub chapter_id: String,
    #[serde(default)]
    pub intent: Option<String>,
    #[serde(default)]
    pub goal: Option<String>,
    #[serde(default)]
    pub cast: Option<Vec<String>>,
    #[serde(default)]
    pub location_id: Option<String>,
    #[serde(default)]
    pub threads: Option<Vec<String>>,
    #[serde(default)]
    pub ending_mood: Option<String>,
    #[serde(default)]
    pub conflicts: Option<String>,
    #[serde(default)]
    pub beats: Option<Vec<crate::store::codex::plan::Beat>>,
    #[serde(default)]
    pub constraints: Option<Vec<String>>,
}

/// 角色语音：文风档案里每个角色的语气与口头禅。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexCharacterVoice {
    #[serde(default)]
    pub entity_id: Option<String>,
    #[serde(default)]
    pub style: String,
    #[serde(default)]
    pub catchphrase: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexStyleProfileDto {
    pub book_id: String,
    pub banned_words: Vec<String>,
    pub must_keep: Vec<String>,
    pub character_voice: Vec<CodexCharacterVoice>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexStyleProfileInput {
    #[serde(default)]
    pub banned_words: Option<Vec<String>>,
    #[serde(default)]
    pub must_keep: Option<Vec<String>>,
    #[serde(default)]
    pub character_voice: Option<Vec<CodexCharacterVoice>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexStyleSampleDto {
    pub id: String,
    pub book_id: String,
    pub text: String,
    pub source_chapter_id: Option<String>,
    pub active: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexStyleSampleInput {
    #[serde(default)]
    pub id: Option<String>,
    pub text: String,
    #[serde(default)]
    pub source_chapter_id: Option<String>,
    #[serde(default)]
    pub active: bool,
}

/// 书级设定集选项（book.codex_options 的投影）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexOptionsDto {
    pub knowledge_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexOptionsInput {
    pub knowledge_enabled: bool,
}

// ---------- 后台任务登记表 ----------

/// 后台任务状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
}

/// 后台任务登记表里的一条：所有不阻塞界面运行的任务都登记在这里，
/// 前端消息队列据此展示进度与结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundTaskDto {
    pub id: String,
    /// 任务种类：`extract_chapter`（章节提取设定）/ `extract_draft`（草稿提取设定）。
    pub kind: String,
    /// 给作者看的任务名，如「提取设定：第 3 章 雪夜来客」。
    pub label: String,
    pub status: TaskStatus,
    /// 进度百分比（0-100）；无法度量进度的任务为 None，前端按不确定进度展示。
    pub progress: Option<u8>,
    /// 当前阶段或结果的说明文字。
    pub message: Option<String>,
    /// 失败原因，仅 failed 状态携带。
    pub error: Option<String>,
    pub created_at: String,
    pub finished_at: Option<String>,
}


// ---------- 数据同步 ----------

/// 同步状态：synced = 整轮完成（含上传）；conflict = 本地已合并、正文冲突待裁决（未上传）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncState {
    Synced,
    Conflict,
}

/// 冲突清单里的一条：正文表同一行双侧都改，等待作者裁决。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncConflictDto {
    pub table: String,
    pub row_id: String,
    /// 人类可读名（chapter / draft 取 title）。
    pub label: String,
    /// 合并时抓取的远端整行（列名 → 值），「用服务上的」裁决时就地覆盖本地。
    pub remote_row: Value,
}

/// sync_run / sync_resolve 的返回。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatusDto {
    pub state: SyncState,
    pub conflicts: Vec<SyncConflictDto>,
    pub last_synced_at: Option<String>,
}

/// 同步页静态状态查询。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatusInfoDto {
    pub remote_url_configured: bool,
    pub last_synced_at: Option<String>,
    pub pending_conflicts: Vec<SyncConflictDto>,
}

/// 裁决动作：use_remote 就地覆盖本地 / use_local 保留本地（上传覆盖远端）/ skip 留在待决清单。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncDecisionAction {
    UseRemote,
    UseLocal,
    Skip,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncDecisionInput {
    pub table: String,
    pub row_id: String,
    pub action: SyncDecisionAction,
}

/// 服务器启动脚本与启动命令文本（同步页一键复制用）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncServerScriptDto {
    pub script: String,
    pub command: String,
}
