/** 页头内的竖向分隔线：与 layout header（Topbar）同款，1px 宽 16px 高，奶油线 token。 */
export function HeaderDivider({ className }: { className?: string }) {
  return <span className={className ? `topbar-sep ${className}` : 'topbar-sep'} aria-hidden />;
}
