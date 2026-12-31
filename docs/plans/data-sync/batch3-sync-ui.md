# 批次 3：数据同步页 UI + 端到端验收

前置：批次 2 已完成（sync_run / sync_resolve / sync_status / get_sync_server_script 命令可用）。
本批交付完整功能。
全局设计见 [plan.md](plan.md)。

## 涉及文件

| 文件 | 现状 |
|---|---|
| `src/router.tsx` | 5 条路由，加 `sync` 条目（handle.label：数据同步） |
| `src/layout/AppShell.tsx` | AppBar 导航读取路由 handle.label，按现有条目模式加入口 |
| `src/pages/SyncPage.tsx` | 新建，零 props 连 store |
| `src/stores/syncStore.ts` | 新建，zustand 职责单一 store |
| `src/api/client.ts` | 追加 sync 命令封装（含 mock 分支） |

UI 规范：奶油主题 token、无硬编码色值、卡片 grid 布局、风格与 SettingsPage 一致（参照其结构）。

## 任务

### T1 路由与导航

- router.tsx 加条目；AppShell 导航入口；页面 label「数据同步」

### T2 syncStore

- state：`{ remoteUrl, token, scriptInfo, status, pendingConflicts, running, error }`
- actions：`loadConfig`（sync_status + get_setting 取 url/token + get_sync_server_script）、`saveConfig`、`runSync`、`resolveConflicts(decisions)`、`stopSync`（set_setting 清 url/token + 状态复位）
- pendingConflicts 来自 sync_status 返回的待决清单

### T3 SyncPage

- 配置区：远端地址 + token 表单（保存按钮）；「停止同步」开关（停用后同步按钮禁用、配置保留）
- 服务器脚本区：脚本内容 + 启动命令展示，一键复制按钮（navigator.clipboard）
- 同步区：同步按钮（running 态禁用 + 进行中提示）、状态区（上次同步时间、最近一次结果、409 重走提示文案由 status 驱动）
- 冲突区：待决冲突卡片列表（章名/草稿名 + 本地/远端修改时间），每条三选按钮「用服务上的 / 用本地的 / 跳过」；顶部「全部用服务上的 / 全部用本地的」；清单清空后自动触发上传（调 sync_resolve 后返回的 status 已含结果）
- 全部文案中文，异常以页面内错误提示呈现，不弹原生框

### T4 端到端验收（本机双库模拟两设备）

1. 准备两个数据目录 + 两份 writers.db（batch1 后的真实 schema），目录 A 写第 5 章、目录 B 写第 6 章
2. python3 启动 sync_server.py（随机端口 + token）
3. A 同步 → B 同步 → 两库均含两章内容；B 再同步幂等无变化
4. A、B 改同一章 → 双方同步后均出现冲突卡片 → 三种裁决各验一路：用服务上的 / 用本地的（验证远端被覆盖）/ 跳过（清单保留、不上传）
5. 删除场景：A 删一个 codex 实体 → 双向同步后 B 端消失、墓碑表有记录
6. 快照回滚：手工把远端库换回旧快照，A 同步能恢复一致
7. 断网/错地址/错 token：页面错误提示清晰，不崩溃

## 验收

- T4 七场景全过
- `pnpm lint` + `tsc -b` + `cargo check` 通过
- UI 与 SettingsPage 风格一致（自查：无 div 裸布局、无硬编码色值/px、遵循 Astryx 规范，`astryx doctor` 如适用）
