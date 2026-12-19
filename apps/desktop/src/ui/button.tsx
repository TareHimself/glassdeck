import type { ButtonHTMLAttributes, ComponentProps } from "react";
import { Link, type LinkProps } from "react-router";
import { classes } from "./classes";
import { BUTTON_BASE, BUTTON_SIZE, BUTTON_VARIANT, BUTTON_WEIGHT, ICON_BUTTON_BASE, ICON_LOOK, ICON_SIZE, ROW_WEIGHT, type ButtonSize, type ButtonVariant } from "./looks";

export type { ButtonSize, ButtonVariant };

type Look = { variant?: ButtonVariant; size?: ButtonSize };

export const buttonClass = ({ variant = "secondary", size = "md" }: Look, className?: string) =>
  classes(BUTTON_BASE, BUTTON_SIZE[size], BUTTON_VARIANT[variant], size === "row" ? ROW_WEIGHT : BUTTON_WEIGHT[variant], className);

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

type IconLook = { look?: keyof typeof ICON_LOOK; size?: keyof typeof ICON_SIZE };

const iconButtonClass = ({ look = "quiet", size = "xs" }: IconLook, className?: string) =>
  classes(ICON_BUTTON_BASE, ICON_LOOK[look], ICON_SIZE[size], className);

/** A square button that shows only an icon, so it always needs an aria-label. */
export function IconButton({ look, size, type = "button", className, ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & IconLook & { "aria-label": string; ref?: ComponentProps<"button">["ref"] }) {
  return <button type={type} className={iconButtonClass({ look, size }, className)} {...rest} />;
}

export function IconLink({ look, size, className, ...rest }: LinkProps & IconLook & { "aria-label": string }) {
  return <Link className={iconButtonClass({ look, size }, className)} {...rest} />;
}

export function CloseIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="2">
      <path d="M3 3l10 10M13 3L3 13" />
    </svg>
  );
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
