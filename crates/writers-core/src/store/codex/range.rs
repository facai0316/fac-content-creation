//! 章节区间工具：所有「按章节取有效值」的区间查询都通过这里的函数。
//!
//! 顺序号 = chapter.order_index + 1，从 1 开始，与旧数据里的章号口径一致；
//! 区间列存章节 id，因此中途插章后有效性自动跟随章节顺序。

use rusqlite::{params, Connection, OptionalExtension};

use crate::shared::error::{AppError, AppResult};

/// 章节顺序号（order_index + 1）；章节不存在时返回 NotFound。
pub fn chapter_order(conn: &Connection, chapter_id: &str) -> AppResult<i64> {
    let order: Option<i64> = conn
        .query_row(
            "SELECT order_index + 1 FROM chapter WHERE id = ?1",
            params![chapter_id],
            |row| row.get(0),
        )
        .optional()?;
    order.ok_or_else(|| AppError::NotFound(format!("章节 {chapter_id}")))
}

/// 区间有效性：起点为空或顺序号不超过当前，且终点为空或顺序号不小于当前。
pub fn is_valid_at(
    conn: &Connection,
    from_chapter_id: Option<&str>,
    to_chapter_id: Option<&str>,
    order: i64,
) -> AppResult<bool> {
    let from_ok = match from_chapter_id {
        None => true,
        Some(id) => chapter_order(conn, id)? <= order,
    };
    let to_ok = match to_chapter_id {
        None => true,
        Some(id) => chapter_order(conn, id)? >= order,
    };
    Ok(from_ok && to_ok)
}

/// 该书处于某顺序号的章节 id；order < 1 或没有对应章节时返回 None。
pub fn chapter_id_at_order(
    conn: &Connection,
    book_id: &str,
    order: i64,
) -> AppResult<Option<String>> {
    if order < 1 {
        return Ok(None);
    }
    let id: Option<String> = conn
        .query_row(
            "SELECT id FROM chapter WHERE book_id = ?1 AND order_index = ?2",
            params![book_id, order - 1],
            |row| row.get(0),
        )
        .optional()?;
    Ok(id)
}
