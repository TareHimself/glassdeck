import type { ButtonHTMLAttributes } from "react";
import { PlusIcon } from "../icons";
import { CloseIcon, IconButton, IconLink } from "../ui";
import { t } from "../texts";

export function AddButton(props: ButtonHTMLAttributes<HTMLButtonElement> & { "aria-label": string }) {
  return (
    <IconButton look="boxed" size="sm" {...props}>
      <PlusIcon />
    </IconButton>
  );
}

export function AddLink({ to, label }: { to: string; label: string }) {
  return (
    <IconLink look="boxed" size="sm" aria-label={label} to={to}>
      <PlusIcon />
    </IconLink>
  );
}

/** The boxed × that closes a drawer. */
export function CloseBox({ onClick }: { onClick: () => void }) {
  return (
    <IconButton look="boxed" size="sm" aria-label={t("common.close")} onClick={onClick}>
      <CloseIcon />
    </IconButton>
  );
}
