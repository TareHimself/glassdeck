import type { ComponentProps, ReactNode } from "react";
import { Input as MantineInput, Stack } from "@mantine/core";
import themeClasses from "../theme.module.css";
import tokens from "../tokens.json";

const SEARCH_ICON_SIZE = 16;
const INPUT_BORDER = 1;
/** Where a search's text starts: its border, left padding, the magnifier and the gap after it */
const SEARCH_TEXT_START = INPUT_BORDER + tokens.space.lg + SEARCH_ICON_SIZE + tokens.space.md;

/** compact is 40px tall; code is compact with code text. */
export type InputVariant = "plain" | "mono" | "search" | "inline" | "compact" | "code";

const SEARCH_ICON = (
  <svg width={SEARCH_ICON_SIZE} height={SEARCH_ICON_SIZE} viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8">
    <circle cx="7" cy="7" r="4.5" />
    <path d="M10.5 10.5L14 14" />
  </svg>
);

/** A search shows a magnifier before its text. */
export function Input({ variant = "plain", size: _size, ...rest }: ComponentProps<"input"> & { variant?: InputVariant }) {
  const search = variant === "search";
  return (
    <MantineInput
      component="input"
      data-kind={variant}
      leftSection={search ? SEARCH_ICON : undefined}
      leftSectionWidth={search ? SEARCH_TEXT_START : undefined}
      leftSectionProps={search ? { className: themeClasses.searchIcon } : undefined}
      wrapperProps={search ? { "data-search-box": true } : undefined}
      {...rest}
    />
  );
}

export function Field({ label, htmlFor, children }: { label: string; htmlFor: string; children: ReactNode }) {
  return (
    <Stack gap="sm">
      <MantineInput.Label htmlFor={htmlFor} className={themeClasses.fieldLabel}>
        {label}
      </MantineInput.Label>
      {children}
    </Stack>
  );
}
