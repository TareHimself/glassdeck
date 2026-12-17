import type { ReactElement, ReactNode } from "react";
import { Menu as MantineMenu } from "@mantine/core";
import { Link, type LinkProps } from "react-router";

/** A dropdown opened by `trigger`; arrow keys, Escape and clicking outside work as expected. */
export function Menu({
  trigger,
  className,
  onClosed,
  children,
}: {
  trigger: ReactElement;
  className?: string;
  /** After it has closed and focus has gone back to the trigger, such as to move focus elsewhere */
  onClosed?: () => void;
  children: ReactNode;
}) {
  return (
    <MantineMenu onClose={onClosed && (() => requestAnimationFrame(onClosed))} transitionProps={{ duration: 0 }}>
      <MantineMenu.Target>{trigger}</MantineMenu.Target>
      <MantineMenu.Dropdown className={className}>{children}</MantineMenu.Dropdown>
    </MantineMenu>
  );
}

export function MenuItem({ danger, disabled, onSelect, children }: { danger?: boolean; disabled?: boolean; onSelect?: () => void; children: ReactNode }) {
  return (
    <MantineMenu.Item color={danger ? "var(--danger)" : undefined} disabled={disabled} onClick={onSelect}>
      {children}
    </MantineMenu.Item>
  );
}

export function MenuLink(props: LinkProps) {
  return <MantineMenu.Item component={Link} {...props} />;
}

export function MenuDivider() {
  return <MantineMenu.Divider />;
}
