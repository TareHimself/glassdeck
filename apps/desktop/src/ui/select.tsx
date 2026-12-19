import { Button as AriaButton, ListBox, ListBoxItem, Popover, Select as AriaSelect, SelectValue } from "react-aria-components";
import { classes } from "./classes";
import { popoverClass } from "./overlay";

export type SelectOption = { value: string; label: string };

/** React Aria skips an empty key in places, so every value is prefixed to let "" be a real choice. */
const toKey = (value: string) => `v:${value}`;
const fromKey = (key: string) => key.slice(2);

/** One choice from a dropdown list, which opens under the box. */
export function Select({
  value,
  options,
  onChange,
  label,
  labelledBy,
  id,
  mono = false,
  compact = false,
  className,
}: {
  value: string;
  options: SelectOption[];
  onChange: (value: string) => void;
  /** Its name when no visible label names it */
  label?: string;
  /** The id of the visible label that names it */
  labelledBy?: string;
  id?: string;
  mono?: boolean;
  /** As tall as a compact Input */
  compact?: boolean;
  className?: string;
}) {
  return (
    <AriaSelect
      id={id}
      aria-label={label}
      aria-labelledby={labelledBy}
      selectedKey={toKey(value)}
      onSelectionChange={(key) => key !== null && onChange(fromKey(String(key)))}
      className={classes("min-w-0", className)}
    >
      <AriaButton
        className={classes(
          "flex w-full cursor-pointer items-center justify-between gap-sm rounded-md border border-line-strong bg-sunken px-md text-left text-lg text-ink outline-none data-focus-visible:border-accent",
          compact ? "h-control-row" : "h-control-md",
          mono && "font-mono text-md",
        )}
      >
        <SelectValue className="truncate" />
        <svg className="size-[12px] shrink-0 text-muted" viewBox="0 0 12 12" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.6">
          <path d="M3 4.5L6 7.5L9 4.5" />
        </svg>
      </AriaButton>
      <Popover offset={6} className={classes(popoverClass, "w-(--trigger-width) overflow-auto")}>
        <ListBox className="flex flex-col outline-none" items={options}>
          {(option) => (
            <ListBoxItem
              id={toKey(option.value)}
              textValue={option.label}
              className={classes(
                "flex min-h-control-row cursor-pointer items-center rounded-sm px-md text-md text-ink outline-none data-focused:bg-selected data-selected:text-accent-soft",
                mono && "font-mono",
              )}
            >
              {option.label}
            </ListBoxItem>
          )}
        </ListBox>
      </Popover>
    </AriaSelect>
  );
}
