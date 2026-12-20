import type { ButtonHTMLAttributes } from "react";
import { CloseIcon, IconButton, IconLink } from "../ui";

const PLUS = (
  <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8">
    <path d="M8 3v10M3 8h10" />
  </svg>
);

export function AddButton(props: ButtonHTMLAttributes<HTMLButtonElement> & { "aria-label": string }) {
  return (
    <IconButton look="boxed" size="sm" {...props}>
      {PLUS}
    </IconButton>
  );
}

export function AddLink({ to, label }: { to: string; label: string }) {
  return (
    <IconLink look="boxed" size="sm" aria-label={label} to={to}>
      {PLUS}
    </IconLink>
  );
}

/** The boxed × that closes a drawer. */
export function CloseBox({ onClick }: { onClick: () => void }) {
  return (
    <IconButton look="boxed" size="sm" aria-label="Close" onClick={onClick}>
      <CloseIcon />
    </IconButton>
  );
}
