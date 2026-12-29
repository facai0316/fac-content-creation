# FCC（发客码文）

面向长篇小说创作的 macOS 桌面应用：书架、工作台、章节编辑与自动保存、供应商/模型配置、Agent 对话与候选稿卡、设定集（条目 / 关系 / 时间线 / 伏笔）与提案确认入库、关系图谱，全部本地持久化（SQLite）。

版面按原型 v3 对齐：米白底 + 嵌套圆角面板、56px 圆形图标轨道、50px 顶栏、344px 右栏胶囊页签、396px 空态卡与轨道上方的选书浮层。

![偷懒模式：候选卡生成、一键插入正文](docs/assets/lazy-mode.gif)

> 偷懒模式实拍：写好梗概发出去，Agent 查设定、写章节、出候选卡，点一下插入正文。

## 产品定位

这不是自动写书工具。它无法替你自动写出一本书——全自动产出的长篇质量撑不住、漏洞百出。它做的是**帮作者提效、降低写作门槛**：作者实测约 30~40 分钟能写完一章（约 3000 字），质量足以满意。

![Agent 自动检索设定集](docs/assets/agent-at-work.gif)

发送梗概后不用教它怎么写：Agent 会自己查实体、翻时间线、读前文，再动笔。

![选中即引用，改写不离开正文](docs/assets/quote-rewrite.gif)

![改写结果以候选卡返回](docs/assets/rewrite-card.gif)

看到不顺手的段落，选中它直接说想要的效果——引用自动带进对话，改写结果以候选卡返回，确认后才落进正文。

## 推荐工作流（作者实测）

1. 在草稿里写本章梗概，开「偷懒模式」让 AI 写完一章初稿。
2. **自己通读一遍 AI 写的内容——这是关键点**。中途不合理的地方直接手改，或标注出来告诉 AI 想要的效果让它改；必要时自己写一些样章。
3. 把章节状态改为「定稿」，自动触发设定集抽取。
4. 快速过一遍抽取出的提案，点确认入库。

## 功能一览

| 设定集 | 模型配置 | 深色模式 |
| --- | --- | --- |
| ![设定集：条目、时间线与关系图谱](docs/assets/codex.gif) | ![供应商与模型配置](docs/assets/model-config.gif) | ![深色模式](docs/assets/dark-mode.gif) |

条目 / 关系 / 时间线 / 伏笔四本账分账管理，定稿自动抽取、提案确认入库；多供应商多模型自由搭配，Key 加密存储；界面跟随系统深浅色。

## 技术栈

| 层 | 选择 |
| --- | --- |
| 桌面壳 | Tauri 2（仅 macOS） |
| 前端 | React 19 + TypeScript + Vite 8 |
| UI | Astryx（`@astryxdesign/core` 0.7.31，本地主题 `studio`） |
| 样式 | Astryx 组件 + 主题 token，无独立 CSS 框架 |
| 数据与业务 | Rust（`crates/writers-core`） |
| 持久化 | SQLite（rusqlite，bundled），WAL |
| 密钥 | SQLite `secret` 表（AES-256-GCM 加密，盐文件派生密钥） |

## 关键选型：rusqlite 而不是 sea-orm

开工前已定死：**rusqlite + 手写版本化迁移**，不引入 ORM。

理由：

1. **单库单机**：只跑 SQLite，不需要 ORM 的多数据库抽象；sea-orm 的 entity/relation 建模在这个体量是纯开销。
2. **SQL 可控**：写作类应用后续大概率要 FTS5 全文检索、`json_each`、窗口函数等 SQLite 特性，手写 SQL 比绕 ORM 更直接。
3. **编译与依赖更轻**：sea-orm 会带来 sqlx/异步运行时与大量过程宏；rusqlite 是同步薄封装，`cargo test` 秒级完成，也方便在 CI 里跑。
4. **迁移透明**：`crates/writers-core/migrations/` 下按版本存放 SQL，`PRAGMA user_version` 推进，每条迁移单独事务，失败回滚；不依赖宏生成。
5. **bundled SQLite**：不依赖 macOS 系统自带的 SQLite 版本，行为在开发机与用户机一致。

代价：需要自己写行映射与迁移清单。当前只有四张表，成本可接受。

## 目录结构

```
crates/writers-core/          # Rust 核心：数据与业务，可在 Linux 编译/测试
  migrations/0001_init.sql    # 初始四张表
  src/
    shared/                   # DTO、错误、事件（叶子模块，不依赖其他模块）
    store/                    # SQLite 连接、PRAGMA、迁移、各表读写
    llm/                      # provider 适配、上下文裁剪、密钥存储
    agent/                    # direct 单次生成 + react 循环骨架
    commands/                 # 应用层用例（AppContext）
  tests/skeleton.rs           # 9 个行为测试
src-tauri/                    # Tauri 外壳：IPC 转发、事件、app_data_dir
src/                          # React 前端
  api/                        # 类型 + Tauri invoke / 浏览器 mock
  components/                 # 轨道、右侧页签、书籍与设置弹窗
  pages/                      # 工作台、设置、占位页
  themes/studio/              # 本地主题：四类语义色
```

依赖方向单向：`commands → agent → llm → shared`，`commands → store → shared`，`shared` 不反向依赖任何模块。

## 数据模型

启动时在 `app_data_dir/writers.db` 执行迁移并开启 WAL（`foreign_keys=ON`、`synchronous=NORMAL`、`busy_timeout=5000`）。

- `provider`：`id`、名称、协议类型、Base URL、`api_key_ref`（密文引用，不存明文）
- `model`：属于 provider（一对多，级联删除），含 `context_window`、`temperature`、`is_default`
- `book`：书名、副标题、简介、状态、时间戳
- `chapter`：属于 book（级联删除），含排序、正文、字数、状态（`draft` / `revise` / `final`）

新建书会在同一事务里生成第 1 章（空正文），与原型一致；章节排序取当前最大值 +1。

API Key 经 AES-256-GCM 加密后存 SQLite `secret` 表（`base64(nonce‖ct)`），加解密密钥由 `app_data_dir/secret.salt` 盐文件经 HKDF-SHA256 派生（参考 fac-data shared/crypto）。provider 表只保存 `db://secret/<provider-id>` 引用；明文全链路不落日志。盐与库分离，防数据库文件被单独拷走时 Key 泄露。

## 运行

### 前端预览（Linux / 任意平台）

```bash
npm install
npm run dev        # http://localhost:5173
npm run build      # tsc -b && vite build
npm run lint
```

浏览器里没有 Tauri 运行时，数据层会自动切到 localStorage 假实现（右下角设置页会显示 `browser`），**只用于看版面与交互**；真实持久化以 macOS 桌面端为准。

### Rust 单测（Linux 可跑）

```bash
cargo test -p writers-core
```

覆盖：迁移建表 + WAL、书籍跨重启持久化、章节级联、章节新建/编辑/状态/字数与跨重启恢复、provider/model CRUD 与默认模型唯一、Key 不落库、入参校验、direct 单次调用、react 工具循环与步数上限、上下文裁剪。

> 若 Linux 机器缺少 C 工具链，可用 `zig cc` 作为 `CC`/链接器（本仓库验证时即如此），不影响 macOS 构建。

### macOS 本地启动

前置：Node ≥ 22.13（Astryx CLI 要求）、Rust stable、Xcode Command Line Tools。

```bash
npm install
npm run tauri:dev          # 启动 Vite + Tauri 窗口
```

首次运行会在 `~/Library/Application Support/com.writersstudio.app/` 生成 `writers.db`。

### macOS 打包

```bash
npm run bundle:mac         # universal（arm64 + x86_64）
npm run bundle:mac:arm64   # 仅 Apple Silicon
# 或
./scripts/bundle-macos.sh
```

产物在 `src-tauri/target/universal-apple-darwin/release/bundle/`（`.app` 与 `.dmg`）。图标由 `src-tauri/icons/source.png` 经 `npx tauri icon` 生成，替换图标后重跑该命令即可。

> 未做 Apple 开发者签名与公证：从浏览器下载的包首次打开提示「已损坏/无法验证」属正常现象，在「系统设置 → 隐私与安全性」点「仍要打开」即可（或执行 `xattr -cr /Applications/FCC.app`）；本机构建的包无此问题。


## AI 生成链路

- **direct 生成**：一次请求完成，少量需要多步工具的任务才显式走 react loop（界面暂未开放 react）。
- **上下文装配**：书名、作品简介（作为设定摘要）、当前章节序号/标题/字数、正文最近 2000 字（按段落裁剪），再加最近 6 轮对话；超出模型上下文窗口时由 `fit_context` 从旧消息开始丢。
- **流式输出**：Rust 解析 OpenAI 兼容 SSE，通过 `ai://chunk` 事件把增量推给前端；命令返回完整 `GenerationResult`（含 usageId）。
- **候选稿**：生成结果只进右栏候选卡，点「插入正文」才追加到当前章节末尾，绝不自动改稿。
- **中断**：`cancel_generation` 置取消标记，流读取在下一个增量处停止，返回已生成部分并标记 `cancelled`。
- **错误分型**：`missing_model` / `invalid_key` / `network` / `provider` / `cancelled`，前端各有对应文案与下一步指引。
- **用量**：每次调用写一条 `usage_log`（模型、动作、估算 token、耗时状态、书/章），用量页后续直接聚合。

快速动作与请求字段：

| 动作 | `action` | 说明 |
| --- | --- | --- |
| 续写 300 字 | `continue` | 从正文末尾续写约 300 字 |
| 查一致性 | `consistency` | 对照设定摘要与正文列矛盾 |
| 润色这段 | `polish` | 优先使用正文选中片段，没有选中则用正文尾部 |
| 自由对话 | `chat` | 直接带问题，附带同样的章节上下文 |

相关命令：`generate_stream(generationId, request)`、`cancel_generation(generationId)`、`list_usage(limit)`。

## 章节编辑

- 正文输入后 800ms 防抖写入 SQLite；切章、切书、失焦、离开页面之前都会先 flush。
- 字数与后端同口径：去掉空白字符后的字符数，前端实时显示，保存后以后端返回值为准。
- 状态在「本章 ⋯」里切换（草稿 / 修订 / 定稿），修改标题也在同一弹窗；两者立即落库。
- 右栏「大纲」列出章节、字数与状态标签，点击切章并自动回到对话页签。
- 重新打开应用会恢复到上次编辑的书与章节（选择偏好存 localStorage，内容以数据库为准）。

## 界面与语义色

- 左侧轨道：菱形 logo、工作台、设定集、版本、运营 & 数据、设置，底部蓝色菱形为选书入口
- 中间主面板：未选书时是一张 empty 卡（「还没有选中的书」+ 选一本书 / 新建一本书）
- 右侧四页签：对话（流式生成 + 候选稿）/ 大纲 / 设定 / 版本
- 语义色（`src/themes/studio/studioTheme.ts`）：蓝=当前、浅蓝=选中、紫=用户、绿=创建；其余为近白灰阶

原型 v3 的像素细节未逐条还原，本轮以结构与数据链路为准。

## 已知限制

1. **Astryx `doctor` 在当前 Linux 沙箱有 2 项环境性失败**：`theme-private-variables` 无法加载任何主题源（连未改动的 `@astryxdesign/theme-neutral` 也报 `'process.env' only accepts a configurable, writable, and enumerable data descriptor`），其余 24 项通过。主题构建（`astryx theme build`）与产物正常，判断为 CLI 的 TS 加载器在该 Node 版本/沙箱下的问题，未通过修改项目代码绕过。
2. **`src-tauri` 未在 Linux 编译验证**：Tauri 依赖 WebKitGTK，本沙箱无系统依赖；业务逻辑放在 `writers-core` 并已通过单测，Tauri 层是薄转发。macOS 上首次 `tauri:dev` 仍是必须的人工验证点。
3. **设定/版本页签仍是占位，react 无界面入口**：本章大纲与设定摘要暂用书名、作品简介、章节标题近似，设定集建表后再替换；react 模式尚未注册具体工具；版本快照未实现。
4. **仅实现 OpenAI 兼容协议**：`kind` 可为任意值，但实际只调用 `/chat/completions` 与 `/models`；Anthropic 原生协议待后续适配。
5. **浏览器预览是 mock**：localStorage 实现，不校验 Rust 侧规则（如温度范围），不能当作验收依据。
6. 章节仅支持纯文本，撤销/重做、查找替换、摘要与版本对比未做。
7. 对话内容只存在内存里，切换章节/重启就清空；生成结果需要手动插入。
8. token 优先采用供应商返回的 usage，没有时按 CJK 1.6 字/token 估算；流式要求供应商支持 OpenAI 兼容 SSE。
9. 未做 macOS 公证（notarization）与自动更新。
