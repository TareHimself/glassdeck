import type { ComponentProps, ReactNode } from "react";
import { classes } from "./classes";

/** compact is 40px tall; code is compact with code text. */
export type InputVariant = "plain" | "mono" | "search" | "inline" | "compact" | "code";

const BASE = "min-w-0 rounded-md border border-line-strong bg-sunken text-ink outline-none placeholder:text-faint focus:border-accent aria-invalid:border-danger";
const VARIANT: Record<Exclude<InputVariant, "search">, string> = {
  plain: "h-control-md px-md text-lg",
  mono: "h-control-md px-md font-mono text-md",
  inline: "h-control-xxs flex-1 px-sm text-lg font-semibold",
  compact: "h-control-row px-md text-lg",
  code: "h-control-row px-md font-mono text-md",
};

const SEARCH_ICON = (
  <svg className="size-[16px] shrink-0" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8">
    <circle cx="7" cy="7" r="4.5" />
    <path d="M10.5 10.5L14 14" />
  </svg>
);

/** A search shows a magnifier before its text. */
export function Input({ variant = "plain", className, ...rest }: Omit<ComponentProps<"input">, "size"> & { variant?: InputVariant }) {
  if (variant === "search")
    return (
      <label className={classes("flex h-control-md min-w-0 items-center gap-md rounded-lg border border-line-strong bg-sunken px-lg text-muted focus-within:border-accent", className)}>
        {SEARCH_ICON}
        <input className="h-full min-w-0 flex-1 border-0 bg-transparent p-0 text-lg text-ink outline-none placeholder:text-faint" {...rest} />
      </label>
    );
  return <input data-kind={variant} className={classes(BASE, VARIANT[variant], className)} {...rest} />;
}

export function Field({ label, htmlFor, children }: { label: string; htmlFor: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-sm">
      <label htmlFor={htmlFor} className="text-md font-medium">
        {label}
      </label>
      {children}
    </div>
  );
}

/** A small muted label over a setting's control; a label when it names one by `htmlFor`. */
export function SettingLabel({ htmlFor, id, children }: { htmlFor?: string; id?: string; children: ReactNode }) {
  const Element = htmlFor ? "label" : "span";
  return (
    <Element htmlFor={htmlFor} id={id} className="text-sm font-semibold text-muted">
      {children}
    </Element>
  );
}
