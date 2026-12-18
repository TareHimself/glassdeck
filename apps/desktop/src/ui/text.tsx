import type { ComponentProps, ElementType, ReactNode } from "react";
import { Link, type LinkProps } from "react-router";
import { classes } from "./classes";

const SIZE = { xs: "text-xs", sm: "text-sm", md: "text-md", lg: "text-lg", xl: "text-xl" } as const;
const TONE = { inherit: "text-inherit", ink: "text-ink", soft: "text-ink-soft", muted: "text-muted", faint: "text-faint", accent: "text-accent-soft", ok: "text-ok", warn: "text-warn", danger: "text-danger" } as const;
const WEIGHT = { regular: "font-regular", medium: "font-medium", semibold: "font-semibold", bold: "font-bold" } as const;

export type TextSize = keyof typeof SIZE;
export type TextTone = keyof typeof TONE;

type TextProps<T extends ElementType> = {
  as?: T;
  size?: TextSize;
  tone?: TextTone;
  weight?: keyof typeof WEIGHT;
  mono?: boolean;
  /** One line, cut with an ellipsis */
  truncate?: boolean;
  /** Takes its size from its parent instead of md */
  inherit?: boolean;
  className?: string;
  children?: ReactNode;
} & Omit<ComponentProps<T>, "as" | "className" | "children" | "size">;

/** Text in one of the token sizes, md unless set; a `p` unless `as` says otherwise. */
export function Text<T extends ElementType = "p">({ as, size = "md", tone, weight, mono, truncate, inherit, className, ...rest }: TextProps<T>) {
  const Element = as ?? "p";
  return <Element className={classes("m-0", !inherit && SIZE[size], tone && TONE[tone], weight && WEIGHT[weight], mono && "font-mono", truncate && "truncate", className)} {...rest} />;
}

/** Level 1 is the page title, level 2 a section or card title. */
export function Title({ level = 1, className, children, ...rest }: { level?: 1 | 2 | 3; className?: string; children: ReactNode } & Omit<ComponentProps<"h1">, "className" | "children">) {
  if (level === 1)
    return (
      <h1 className={classes("m-0 text-title leading-tight font-bold tracking-tight", className)} {...rest}>
        {children}
      </h1>
    );
  const Element = level === 2 ? "h2" : "h3";
  return (
    <Element className={classes("m-0 text-md font-semibold", className)} {...rest}>
      {children}
    </Element>
  );
}

/** A small, muted card or section heading. */
export function SectionTitle({ className, children, ...rest }: { className?: string; children: ReactNode } & Omit<ComponentProps<"h2">, "className" | "children">) {
  return (
    <h2 className={classes("m-0 text-sm font-semibold text-muted", className)} {...rest}>
      {children}
    </h2>
  );
}

const QUIET_LINK = "inline-flex items-center gap-sm self-start text-sm font-medium text-muted no-underline hover:text-ink";

/** A muted link to another page, such as "‹ Backgrounds". */
export function QuietLink({ className, ...rest }: LinkProps) {
  return <Link className={classes(QUIET_LINK, className)} {...rest} />;
}

/** Looks like a QuietLink but acts in place. */
export function QuietButton({ className, type = "button", ...rest }: ComponentProps<"button">) {
  return <button type={type} className={classes(QUIET_LINK, "cursor-pointer border-0 bg-transparent p-0 text-left", className)} {...rest} />;
}

/** A link in running text. */
export function TextLink({ className, ...rest }: LinkProps) {
  return <Link className={classes("text-accent-soft hover:text-accent-light", className)} {...rest} />;
}
