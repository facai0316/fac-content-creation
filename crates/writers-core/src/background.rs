//! 后台任务登记表：所有不阻塞界面运行的任务在这里登记状态，前端消息队列
//! 据此展示进度与结果（事件 `task://update`，每次状态变化广播整条任务）。
//! 只驻留内存，应用重启后清空；终态任务保留最近 `MAX_TASKS` 条。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use crate::shared::dto::{BackgroundTaskDto, TaskStatus};
use crate::shared::error::AppResult;
use crate::shared::now_iso;

/// 登记表里最多保留的任务条数；超出时丢弃最早的终态任务。
const MAX_TASKS: usize = 100;

/// 任务状态变化的监听方（Tauri 层在这里广播事件）。
pub type TaskNotifier = Box<dyn Fn(&BackgroundTaskDto) + Send>;

#[derive(Default)]
pub struct BackgroundTaskRegistry {
    tasks: Mutex<Vec<BackgroundTaskDto>>,
    seq: AtomicU64,
    notifier: Mutex<Option<TaskNotifier>>,
}

impl BackgroundTaskRegistry {
    /// 登记一个开始执行的任务，返回它的 id。
    pub fn begin(&self, kind: &str, label: &str) -> String {
        let seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let task = BackgroundTaskDto {
            id: format!("task-{seq}"),
            kind: kind.to_string(),
            label: label.to_string(),
            status: TaskStatus::Running,
            progress: None,
            message: None,
            error: None,
            created_at: now_iso(),
            finished_at: None,
        };
        self.lock().push(task.clone());
        self.publish(&task);
        task.id
    }

    /// 更新进度与阶段说明；任务不存在或已是终态时忽略。
    pub fn update(&self, id: &str, progress: Option<u8>, message: &str) {
        let mut tasks = self.lock();
        let Some(task) = tasks.iter_mut().find(|task| task.id == id && !Self::is_terminal(task.status))
        else {
            return;
        };
        task.progress = progress;
        task.message = Some(message.to_string());
        let snapshot = task.clone();
        drop(tasks);
        self.publish(&snapshot);
    }

    /// 标记终态：`outcome` 是结果摘要（成功）或失败原因。返回更新后的任务。
    pub fn finish(&self, id: &str, outcome: Result<&str, &str>) -> AppResult<BackgroundTaskDto> {
        let mut tasks = self.lock();
        let task = tasks
            .iter_mut()
            .find(|task| task.id == id && !Self::is_terminal(task.status))
            .ok_or_else(|| crate::shared::error::AppError::NotFound(format!("后台任务 {id}")))?;
        match outcome {
            Ok(message) => {
                task.status = TaskStatus::Succeeded;
                task.progress = Some(100);
                task.message = Some(message.to_string());
            }
            Err(error) => {
                task.status = TaskStatus::Failed;
                task.error = Some(error.to_string());
            }
        }
        task.finished_at = Some(now_iso());
        let snapshot = task.clone();
        drop(tasks);
        Self::trim(&mut self.lock());
        self.publish(&snapshot);
        Ok(snapshot)
    }

    /// 全部任务，新的在前。
    pub fn list(&self) -> Vec<BackgroundTaskDto> {
        let mut tasks = self.lock().clone();
        tasks.reverse();
        tasks
    }

    /// 设置状态变化的监听方（重复调用以后者为准）。
    pub fn set_notifier(&self, notifier: TaskNotifier) {
        *self.notifier.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(notifier);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<BackgroundTaskDto>> {
        self.tasks.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn is_terminal(status: TaskStatus) -> bool {
        matches!(status, TaskStatus::Succeeded | TaskStatus::Failed)
    }

    /// 超出上限时从最早的终态任务开始丢弃；运行中的任务不丢，全是运行中就不再丢。
    fn trim(tasks: &mut Vec<BackgroundTaskDto>) {
        while tasks.len() > MAX_TASKS {
            let Some(index) = tasks.iter().position(|task| Self::is_terminal(task.status)) else {
                return;
            };
            tasks.remove(index);
        }
    }

    fn publish(&self, task: &BackgroundTaskDto) {
        let notifier = self.notifier.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(notifier) = notifier.as_ref() {
            notifier(task);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifecycle_is_recorded_newest_first() {
        let registry = BackgroundTaskRegistry::default();
        let first = registry.begin("extract_chapter", "提取设定：第 1 章");
        registry.update(&first, None, "模型正在读取正文…");
        let second = registry.begin("extract_draft", "提取设定：草稿");
        registry.finish(&second, Err("模型超时")).expect("标记失败");
        registry.finish(&first, Ok("新增 2 条提案")).expect("标记成功");

        let tasks = registry.list();
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0].id, second, "新的在前");
        assert_eq!(tasks[0].status, TaskStatus::Failed);
        assert_eq!(tasks[0].error.as_deref(), Some("模型超时"));
        assert_eq!(tasks[1].status, TaskStatus::Succeeded);
        assert_eq!(tasks[1].progress, Some(100));
        assert!(tasks[1].finished_at.is_some());
    }

    #[test]
    fn updates_to_finished_tasks_are_ignored() {
        let registry = BackgroundTaskRegistry::default();
        let id = registry.begin("extract_chapter", "提取设定");
        registry.finish(&id, Ok("完成")).expect("标记成功");
        registry.update(&id, Some(50), "迟到的进度");
        assert!(registry.finish(&id, Err("迟到的失败")).is_err(), "终态任务不可再改");
        let task = &registry.list()[0];
        assert_eq!(task.status, TaskStatus::Succeeded);
        assert_eq!(task.message.as_deref(), Some("完成"));
    }

    #[test]
    fn trim_drops_oldest_finished_tasks_first() {
        let registry = BackgroundTaskRegistry::default();
        let running = registry.begin("extract_chapter", "仍在运行");
        for index in 0..MAX_TASKS {
            let id = registry.begin("extract_chapter", &format!("已完成 {index}"));
            registry.finish(&id, Ok("完成")).expect("标记成功");
        }
        let tasks = registry.list();
        assert_eq!(tasks.len(), MAX_TASKS);
        assert!(tasks.iter().any(|task| task.id == running), "运行中的任务不丢");
        assert!(!tasks.iter().any(|task| task.label == "已完成 0"), "最早的终态任务先丢");
    }
}
