import type { ButtonHTMLAttributes } from "react";
import { Button as MantineButton } from "@mantine/core";
import { Link, type LinkProps } from "react-router";

export type ButtonVariant = "primary" | "secondary" | "quiet" | "danger";

type Variant = { variant?: ButtonVariant; size?: "sm" | "compact" | "md" };

const MANTINE_VARIANT = { primary: "filled", secondary: "default", quiet: "subtle", danger: "default" } as const;

/** `autoFocus` also asks a surrounding dialog, which otherwise focuses its first control, to start on this button. */
export function Button({ variant = "secondary", type = "button", color: _color, ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & Variant) {
  return <MantineButton type={type} variant={MANTINE_VARIANT[variant]} data-danger={variant === "danger" || undefined} data-autofocus={rest.autoFocus || undefined} {...rest} />;
}

export function ButtonLink({ variant = "secondary", ...rest }: LinkProps & Variant) {
  return <MantineButton component={Link} variant={MANTINE_VARIANT[variant]} {...rest} />;
}
