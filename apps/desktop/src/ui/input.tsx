import type { ComponentProps, ReactNode } from "react";
import { classes } from "./classes";
import { INPUT_BASE, INPUT_VARIANT, SEARCH_BOX, SEARCH_INPUT, SETTING_LABEL, type InputVariant } from "./looks";

export type { InputVariant };

const SEARCH_ICON = (
  <svg className="size-[16px] shrink-0" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8">
    <circle cx="7" cy="7" r="4.5" />
    <path d="M10.5 10.5L14 14" />
  </svg>
);

/** A search shows a magnifier before its text. */
export function Input({ variant = "plain", className, style, ...rest }: Omit<ComponentProps<"input">, "size"> & { variant?: InputVariant }) {
  if (variant === "search")
    return (
      <label className={classes(SEARCH_BOX, className)} style={style}>
        {SEARCH_ICON}
        <input className={SEARCH_INPUT} {...rest} />
      </label>
    );
  return <input data-kind={variant} className={classes(INPUT_BASE, INPUT_VARIANT[variant], className)} style={style} {...rest} />;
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
    <Element htmlFor={htmlFor} id={id} className={SETTING_LABEL}>
      {children}
    </Element>
  );
}
