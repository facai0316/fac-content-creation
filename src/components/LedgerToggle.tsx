/** 钉住 / 锁定 / 启用等轻量开关按钮：统一幽灵态，true 时加图标 + 标识（即时保存）。 */
import type { ReactNode } from 'react';
import { Button } from '@astryxdesign/core/Button';

export function LedgerToggle({
  isOn,
  onLabel,
  offLabel,
  icon,
  onToggle,
}: {
  isOn: boolean;
  onLabel: string;
  offLabel: string;
  icon: ReactNode;
  onToggle: () => void;
}) {
  return (
    <Button
      label={isOn ? onLabel : offLabel}
      size="sm"
      variant="ghost"
      tooltip={isOn ? `取消${offLabel}` : offLabel}
      icon={isOn ? icon : undefined}
      onClick={onToggle}
    />
  );
}
