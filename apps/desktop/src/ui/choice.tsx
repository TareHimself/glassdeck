import type { ReactNode } from "react";
import { Radio, RadioGroup } from "react-aria-components";
import { classes } from "./classes";
import { surfaceClass } from "./card";

/** One choice out of a list of rows, each with a name and an optional line under it. */
export function RadioRows<T extends string>({
  label,
  labelledBy,
  options,
  value,
  onChange,
}: {
  /** Its name when no visible heading names it */
  label?: string;
  /** The id of the heading that names it */
  labelledBy?: string;
  options: { value: T; name: ReactNode; detail?: ReactNode }[];
  /** Nothing is chosen while it's null, such as before the setting has loaded */
  value: T | null;
  onChange: (value: T) => void;
}) {
  return (
    <RadioGroup aria-label={label} aria-labelledby={labelledBy} value={value} onChange={(next) => onChange(next as T)} className={classes(surfaceClass, "flex flex-col overflow-hidden")}>
      {options.map((option) => (
        <Radio
          key={option.value}
          value={option.value}
          className="group flex min-h-control-lg cursor-pointer items-center gap-md px-lg py-md outline-none not-first:border-t not-first:border-line data-focus-visible:bg-raised"
        >
          <span className="flex size-[20px] shrink-0 items-center justify-center rounded-round border border-control-border bg-sunken group-data-selected:border-accent">
            <span className="hidden size-[10px] rounded-round bg-accent group-data-selected:block" />
          </span>
          <span className="flex flex-col">
            <span className="font-medium">{option.name}</span>
            {option.detail && <span className="text-sm text-muted">{option.detail}</span>}
          </span>
        </Radio>
      ))}
    </RadioGroup>
  );
}
