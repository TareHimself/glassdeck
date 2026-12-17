import type { ButtonHTMLAttributes } from "react";
import { ActionIcon } from "@mantine/core";
import { Link } from "react-router";

const PLUS = (
  <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8">
    <path d="M8 3v10M3 8h10" />
  </svg>
);

export function AddButton({ color: _color, ...props }: ButtonHTMLAttributes<HTMLButtonElement> & { "aria-label": string }) {
  return (
    <ActionIcon variant="default" size="lg" radius="md" data-add {...props}>
      {PLUS}
    </ActionIcon>
  );
}

export function AddLink({ to, label }: { to: string; label: string }) {
  return (
    <ActionIcon component={Link} variant="default" size="lg" radius="md" data-add aria-label={label} to={to}>
      {PLUS}
    </ActionIcon>
  );
}
