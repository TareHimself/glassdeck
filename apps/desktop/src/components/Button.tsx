import type { ButtonHTMLAttributes } from "react";
import { Button as MantineButton } from "@mantine/core";
import { Link, type LinkProps } from "react-router";

export type ButtonVariant = "primary" | "secondary" | "quiet" | "attention" | "danger" | "dangerSolid" | "saved" | "done";

type Variant = { variant?: ButtonVariant; size?: "sm" | "compact" | "row" | "md" };

const MANTINE_VARIANT = { primary: "filled", secondary: "default", quiet: "subtle", attention: "filled", danger: "default", dangerSolid: "default", saved: "filled", done: "default" } as const;
const DANGER = { danger: "outline", dangerSolid: "solid" } as const;

/** `autoFocus` also asks a surrounding dialog, which otherwise focuses its first control, to start on this button. */
export function Button({ variant = "secondary", type = "button", color: _color, ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & Variant) {
  return <MantineButton type={type} variant={MANTINE_VARIANT[variant]} data-danger={variant === "danger" || variant === "dangerSolid" ? DANGER[variant] : undefined} data-attention={variant === "attention" || undefined} data-saved={variant === "saved" || undefined} data-done={variant === "done" || undefined} data-autofocus={rest.autoFocus || undefined} {...rest} />;
}

export function ButtonLink({ variant = "secondary", ...rest }: LinkProps & Variant) {
  return <MantineButton component={Link} variant={MANTINE_VARIANT[variant]} {...rest} />;
}
