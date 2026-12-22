import { useState, type ReactNode } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Text } from '@astryxdesign/core/Text';
import { Button } from '@astryxdesign/core/Button';
import { Icon } from '@astryxdesign/core/Icon';
import { List, ListItem } from '@astryxdesign/core/List';
import {
  SegmentedControl,
  SegmentedControlItem,
} from '@astryxdesign/core/SegmentedControl';
import { BookOpenIcon, ClockIcon, PlusIcon } from '@heroicons/react/24/outline';
import {
  selectSelectedBook,
  selectSelectedChapter,
  useWorkspaceStore,
} from '../stores/workspaceStore';
import { StatusBadge } from './StatusBadge';

type SideTab = 'outline' | 'codex' | 'versions';

const TABS: { key: SideTab; label: string }[] = [
  { key: 'outline', label: '章节' },
  { key: 'codex', label: '设定' },
  { key: 'versions', label: '版本' },
];

/** 侧栏占位：图标 + 说明文案。 */
function SideEmpty({
  icon,
  children,
}: {
  icon: typeof BookOpenIcon;
  children: ReactNode;
}) {
  return (
    <Stack className="side-empty" hAlign="center" vAlign="center" gap={2}>
      <Icon icon={icon} size="sm" color="secondary" />
      <Text type="supporting" color="secondary">
        {children}
      </Text>
    </Stack>
  );
}

export function RightPanel() {
  const [activeTab, setActiveTab] = useState<SideTab>('outline');
  const book = useWorkspaceStore(selectSelectedBook);
  const chapters = useWorkspaceStore((state) => state.chapters);
  const chapter = useWorkspaceStore(selectSelectedChapter);
  const selectChapter = useWorkspaceStore((state) => state.selectChapter);
  const createChapter = useWorkspaceStore((state) => state.createChapter);

  return (
    <aside className="side" aria-label="章节侧栏">
      <Stack paddingInline={3} paddingBlock={2}>
        <SegmentedControl
          size="sm"
          layout="fill"
          value={activeTab}
          onChange={(value) => setActiveTab(value as SideTab)}
          label="侧栏视图">
          {TABS.map((tab) => (
            <SegmentedControlItem
              key={tab.key}
              value={tab.key}
              label={tab.label}
            />
          ))}
        </SegmentedControl>
      </Stack>

      <Stack className="side-body" direction="vertical">
        {!book ? (
          <SideEmpty icon={BookOpenIcon}>
            还没有选书。
            <br />
            从 AppBar 底部的「选书」里挑一本，章节会列在这里。
          </SideEmpty>
        ) : activeTab === 'outline' ? (
          <Stack direction="vertical" gap={1}>
            <Stack
              className="side-section-head"
              direction="horizontal"
              hAlign="between"
              vAlign="center">
              <Text type="label" color="secondary">
                章节 · {chapters.length}
              </Text>
              <Button
                label="新建章节"
                size="sm"
                variant="primary"
                icon={<Icon icon={PlusIcon} size="xsm" color="inherit" />}
                onClick={() => void createChapter()}
              />
            </Stack>
            {chapters.length === 0 ? (
              <SideEmpty icon={BookOpenIcon}>这本书还没有章节</SideEmpty>
            ) : (
              <List density="compact" edge="outset">
                {chapters.map((item) => (
                  <ListItem
                    key={item.id}
                    itemKey={item.id}
                    isSelected={item.id === chapter?.id}
                    startContent={
                      <Icon icon={BookOpenIcon} size="sm" color="secondary" />
                    }
                    label={item.title}
                    endContent={
                      <Stack direction="horizontal" gap={1.5} vAlign="center">
                        <StatusBadge status={item.status} />
                        <Text type="supporting" color="secondary">
                          {item.wordCount > 0 ? `${item.wordCount} 字` : '空'}
                        </Text>
                      </Stack>
                    }
                    onClick={() => selectChapter(item.id)}
                  />
                ))}
              </List>
            )}
          </Stack>
        ) : activeTab === 'versions' ? (
          <SideEmpty icon={ClockIcon}>
            本章还没有历史版本
            <br />
            自动保存只更新当前稿，版本快照在下一版接入
          </SideEmpty>
        ) : activeTab === 'codex' ? (
          <SideEmpty icon={BookOpenIcon}>
            设定集还没接入
            <br />
            人物、地点与伏笔会在这里跟着书走
          </SideEmpty>
        ) : null}
      </Stack>
    </aside>
  );
}
