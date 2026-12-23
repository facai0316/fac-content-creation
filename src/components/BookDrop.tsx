import { Stack } from '@astryxdesign/core/Layout';
import { Text } from '@astryxdesign/core/Text';
import { useWorkspaceStore } from '../stores/workspaceStore';
import { useUiStore } from '../stores/uiStore';

/** 轨道上方的选书浮层，对应原型 v3 的 bookdrop。行尾操作悬停时出现。 */
export function BookDrop() {
  const books = useWorkspaceStore((state) => state.books);
  const selectedBookId = useWorkspaceStore((state) => state.selectedBookId);
  const selectBook = useWorkspaceStore((state) => state.selectBook);
  const closeBookDrop = useUiStore((state) => state.closeBookDrop);
  const openNewBook = useUiStore((state) => state.openNewBook);
  const openEditBook = useUiStore((state) => state.openEditBook);
  const openDeleteBook = useUiStore((state) => state.openDeleteBook);

  return (
    <Stack className="bookdrop" direction="vertical" gap={0.5}>
      <Stack className="bd-head">
        <Text type="label">选书</Text>
      </Stack>
      {books.length === 0 ? (
        <Stack paddingInline={1} paddingBlock={1}>
          <Text type="supporting" color="secondary">
            书架还是空的，先创建一本。
          </Text>
        </Stack>
      ) : (
        books.map((book) => (
          <button
            key={book.id}
            type="button"
            className={`bd-row${book.id === selectedBookId ? ' is-current' : ''}`}
            onClick={() => {
              selectBook(book.id);
              closeBookDrop();
            }}>
            <Stack className="bd-cover" hAlign="center" vAlign="center">
              <Text type="label">{book.title.slice(0, 1)}</Text>
            </Stack>
            <Stack className="bd-meta" direction="vertical" gap={0.5}>
              <Stack className="name">
                <Text type="label">{book.title}</Text>
              </Stack>
              <Stack className="meta">
                <Text type="supporting" color="secondary">
                  {book.status === 'draft' ? '草稿' : book.status} ·{' '}
                  {book.chapterCount} 章
                </Text>
              </Stack>
            </Stack>
            {book.id === selectedBookId ? (
              <Stack className="bd-now">
                <Text type="supporting">当前</Text>
              </Stack>
            ) : null}
            <Stack className="bd-actions" direction="horizontal" gap={0.5}>
              <button
                type="button"
                className="bd-action"
                aria-label={`编辑《${book.title}》`}
                onClick={(event) => {
                  event.stopPropagation();
                  openEditBook(book.id);
                }}>
                编辑
              </button>
              <button
                type="button"
                className="bd-action is-danger"
                aria-label={`删除《${book.title}》`}
                onClick={(event) => {
                  event.stopPropagation();
                  openDeleteBook(book.id);
                }}>
                删除
              </button>
            </Stack>
          </button>
        ))
      )}
      <button
        type="button"
        className="bd-create"
        onClick={() => {
          closeBookDrop();
          openNewBook();
        }}>
        创建新书
      </button>
    </Stack>
  );
}
