// The class recipes the components are made of. scripts/design-system.mjs builds the boards' classes from these too, so a board button is the app's button.

export type ButtonVariant = "primary" | "secondary" | "quiet" | "attention" | "warnOutline" | "danger" | "dangerSolid" | "saved" | "done";
export type ButtonSize = "sm" | "compact" | "row" | "md";

/** Each group sets its own properties only, so no two classes on a button fight over one. */
export const BUTTON_BASE =
  "inline-flex shrink-0 cursor-pointer items-center justify-center gap-sm border whitespace-nowrap no-underline aria-pressed:border-accent disabled:cursor-not-allowed";

export const BUTTON_VARIANT: Record<ButtonVariant, string> = {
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
export const BUTTON_WEIGHT: Record<ButtonVariant, "font-medium" | "font-semibold"> = {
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

export const BUTTON_SIZE: Record<ButtonSize, string> = {
  md: "min-h-control-md rounded-lg px-lg text-md leading-none",
  sm: "min-h-control-sm rounded-lg px-lg text-sm leading-none",
  compact: "min-h-control-row rounded-md px-md text-md leading-none",
  row: "min-h-control-row rounded-lg px-lg text-md leading-none",
};

/** A row button reads as heavy whatever its variant */
export const ROW_WEIGHT = "font-semibold";

export const ICON_BUTTON_BASE = "inline-flex shrink-0 cursor-pointer items-center justify-center border p-0 no-underline disabled:cursor-not-allowed disabled:opacity-50";

/** Boxed is the small square beside a card's title, such as its + */
export const ICON_LOOK = {
  quiet: "rounded-lg border-transparent bg-transparent text-muted hover:bg-raised hover:text-ink",
  secondary: "rounded-lg border-line-strong bg-surface text-ink hover:bg-raised",
  boxed: "rounded-md border-line-strong bg-sunken text-ink hover:bg-raised",
} as const;
export const ICON_SIZE = { xxs: "size-control-xxs", xs: "size-control-xs", sm: "size-control-sm", row: "size-control-row", md: "size-control-md" } as const;

/** compact is 40px tall; code is compact with code text. */
export type InputVariant = "plain" | "mono" | "search" | "inline" | "compact" | "code";

export const INPUT_BASE = "min-w-0 rounded-md border border-line-strong bg-sunken text-ink outline-none placeholder:text-faint focus:border-accent aria-invalid:border-danger";
export const INPUT_VARIANT: Record<Exclude<InputVariant, "search">, string> = {
  plain: "h-control-md px-md text-lg",
  mono: "h-control-md px-md font-mono text-md",
  inline: "h-control-xxs flex-1 px-sm text-lg font-semibold",
  compact: "h-control-row px-md text-lg",
  code: "h-control-row px-md font-mono text-md",
};
export const SEARCH_BOX = "flex h-control-md min-w-0 items-center gap-md rounded-lg border border-line-strong bg-sunken px-lg text-muted focus-within:border-accent";
export const SEARCH_INPUT = "h-full min-w-0 flex-1 border-0 bg-transparent p-0 text-lg text-ink outline-none placeholder:text-faint";

export const SEGMENT_TRACK = "flex gap-xs self-start rounded-lg border border-line bg-sunken p-xs";
export const SEGMENT = "flex cursor-pointer items-center justify-center gap-sm rounded-sm border-0 bg-transparent whitespace-nowrap no-underline text-muted hover:text-ink";
export const SEGMENT_SIZE = { normal: "min-h-control-row px-lg text-md font-medium", compact: "min-h-control-xs px-md text-sm font-regular" } as const;
export const SEGMENT_PICKED = "data-selected:bg-selected data-selected:text-ink";
export const SEGMENT_PICKED_ACCENT = "data-selected:bg-accent data-selected:text-accent-ink";
export const SEGMENT_CURRENT_PAGE = "aria-[current=page]:bg-selected aria-[current=page]:text-ink";

/** The card's own box: a raised surface with its border, without layout. */
export const SURFACE = "rounded-xl border border-line bg-surface";
export const CARD = "relative flex flex-col gap-md p-lg";
/** A tight card for a list of rows, which bring their own padding */
export const LIST_CARD = "relative flex flex-col gap-xs p-sm";

export const PAGE_TITLE = "m-0 text-title leading-tight font-bold tracking-tight";
export const SECTION_TITLE = "m-0 text-sm font-semibold text-muted";
export const SETTING_LABEL = "text-sm font-semibold text-muted";
export const QUIET_LINK = "inline-flex items-center gap-sm self-start text-sm font-medium text-muted no-underline hover:text-ink";
