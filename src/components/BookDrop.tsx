import { Stack } from '@astryxdesign/core/Layout';
import { Text } from '@astryxdesign/core/Text';
import { useWorkspaceStore } from '../stores/workspaceStore';
import { useUiStore } from '../stores/uiStore';

/** 轨道上方的选书浮层，对应原型 v3 的 bookdrop。 */
export function BookDrop() {
  const books = useWorkspaceStore((state) => state.books);
  const selectedBookId = useWorkspaceStore((state) => state.selectedBookId);
  const selectBook = useWorkspaceStore((state) => state.selectBook);
  const closeBookDrop = useUiStore((state) => state.closeBookDrop);
  const openNewBook = useUiStore((state) => state.openNewBook);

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
