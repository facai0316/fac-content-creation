/** 菱形标记：轨道 logo、选书入口与语义色图例共用。 */

type Tone = 'current' | 'selected' | 'user' | 'create' | 'muted';

const TONES: Record<Tone, string> = {
  current: 'var(--color-current)',
  selected: 'var(--color-selected)',
  user: 'var(--color-user)',
  create: 'var(--color-create)',
  muted: 'var(--color-border)',
};

export function DiamondMark({
  size = 24,
  tone = 'current',
}: {
  size?: number;
  tone?: Tone;
}) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      aria-hidden="true"
      focusable="false">
      <path d="M12 1.8 22.2 12 12 22.2 1.8 12Z" fill={TONES[tone]} />
    </svg>
  );
}
