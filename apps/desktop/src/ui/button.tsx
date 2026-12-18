import type { ButtonHTMLAttributes, ComponentProps } from "react";
import { Link, type LinkProps } from "react-router";
import { classes } from "./classes";

export type ButtonVariant = "primary" | "secondary" | "quiet" | "attention" | "warnOutline" | "danger" | "dangerSolid" | "saved" | "done";
export type ButtonSize = "sm" | "compact" | "row" | "md";

/** Each group sets its own properties only, so no two classes on a button fight over one. */
const BASE =
  "inline-flex shrink-0 cursor-pointer items-center justify-center gap-sm border leading-none whitespace-nowrap no-underline aria-pressed:border-accent disabled:cursor-not-allowed";

const VARIANT: Record<ButtonVariant, string> = {
  primary: "border-transparent bg-accent text-accent-ink disabled:opacity-50",
  secondary: "border-line-strong bg-surface text-ink hover:bg-raised disabled:opacity-50",
  quiet: "border-transparent bg-transparent text-ink hover:bg-raised disabled:opacity-50",
  attention: "border-transparent bg-attention text-accent-ink disabled:opacity-50",
  warnOutline: "border-warn-line bg-transparent text-ink hover:bg-raised disabled:opacity-50",
  danger: "border-danger-line bg-transparent text-danger disabled:opacity-50",
  dangerSolid: "border-transparent bg-danger-solid text-accent-ink disabled:opacity-50",
  saved: "border-transparent bg-ok text-accent-ink disabled:opacity-50",
  done: "border-line-strong bg-transparent text-muted disabled:cursor-default",
};

/** Filled buttons and finished states read in the heavier weight */
const WEIGHT: Record<ButtonVariant, "font-medium" | "font-semibold"> = {
  primary: "font-semibold",
  secondary: "font-medium",
  quiet: "font-medium",
  attention: "font-semibold",
  warnOutline: "font-medium",
  danger: "font-medium",
  dangerSolid: "font-medium",
  saved: "font-semibold",
  done: "font-semibold",
};

const SIZE: Record<ButtonSize, string> = {
  md: "min-h-control-md rounded-lg px-lg text-md",
  sm: "min-h-control-sm rounded-lg px-lg text-sm",
  compact: "min-h-control-row rounded-md px-md text-md",
  row: "min-h-control-row rounded-lg px-lg text-md",
};

type Look = { variant?: ButtonVariant; size?: ButtonSize };

export const buttonClass = ({ variant = "secondary", size = "md" }: Look, className?: string) =>
  classes(BASE, SIZE[size], VARIANT[variant], size === "row" ? "font-semibold" : WEIGHT[variant], className);

export function Button({ variant, size, type = "button", className, ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & Look & { ref?: ComponentProps<"button">["ref"] }) {
  return <button type={type} className={buttonClass({ variant, size }, className)} {...rest} />;
}

export function ButtonLink({ variant, size, className, ...rest }: LinkProps & Look) {
  return <Link className={buttonClass({ variant, size }, className)} {...rest} />;
}

/** A button that opens a web page in the browser. */
export function ButtonAnchor({ variant, size, className, ...rest }: Omit<ComponentProps<"a">, "target" | "rel"> & Look & { href: string }) {
  return <a target="_blank" rel="noreferrer" className={buttonClass({ variant, size }, className)} {...rest} />;
}

/** Boxed is the small square beside a card's title, such as its + */
const ICON_LOOK = {
  quiet: "rounded-lg border-transparent bg-transparent text-muted hover:bg-raised hover:text-ink",
  secondary: "rounded-lg border-line-strong bg-surface text-ink hover:bg-raised",
  boxed: "rounded-md border-line-strong bg-sunken text-ink hover:bg-raised",
} as const;
const ICON_SIZE = { xxs: "size-control-xxs", xs: "size-control-xs", sm: "size-control-sm", row: "size-control-row", md: "size-control-md" } as const;

type IconLook = { look?: keyof typeof ICON_LOOK; size?: keyof typeof ICON_SIZE };

const iconButtonClass = ({ look = "quiet", size = "xs" }: IconLook, className?: string) =>
  classes("inline-flex shrink-0 cursor-pointer items-center justify-center border p-0 no-underline disabled:cursor-not-allowed disabled:opacity-50", ICON_LOOK[look], ICON_SIZE[size], className);

/** A square button that shows only an icon, so it always needs an aria-label. */
export function IconButton({ look, size, type = "button", className, ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & IconLook & { "aria-label": string; ref?: ComponentProps<"button">["ref"] }) {
  return <button type={type} className={iconButtonClass({ look, size }, className)} {...rest} />;
}

export function IconLink({ look, size, className, ...rest }: LinkProps & IconLook & { "aria-label": string }) {
  return <Link className={iconButtonClass({ look, size }, className)} {...rest} />;
}

/** A row of buttons, such as a dialog's Cancel and main action at its bottom right. */
export function ButtonRow({ align = "end", className, children }: { align?: "start" | "end"; className?: string; children: React.ReactNode }) {
  return <div className={classes("flex flex-wrap items-center gap-sm", align === "end" ? "justify-end" : "justify-start", className)}>{children}</div>;
}

/** No look of its own, for a card, tile or row that styles itself. */
export const plainClass = "cursor-pointer appearance-none border-0 bg-transparent p-0 text-left text-md text-inherit no-underline";

export function PlainButton({ type = "button", className, ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & { ref?: ComponentProps<"button">["ref"] }) {
  return <button type={type} className={classes(plainClass, className)} {...rest} />;
}

export function PlainLink({ className, ...rest }: LinkProps) {
  return <Link className={classes(plainClass, className)} {...rest} />;
}
