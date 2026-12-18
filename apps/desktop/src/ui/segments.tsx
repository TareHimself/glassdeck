import type { ReactNode } from "react";
import { ToggleButton, ToggleButtonGroup } from "react-aria-components";
import { NavLink } from "react-router";
import { classes } from "./classes";

const TRACK = "flex gap-xs self-start rounded-lg border border-line bg-sunken p-xs";
const SEGMENT = "flex cursor-pointer items-center justify-center gap-sm rounded-sm border-0 bg-transparent whitespace-nowrap no-underline hover:text-ink";
const SEGMENT_SIZE = { normal: "min-h-control-row px-lg text-md font-medium", compact: "min-h-control-xs px-md text-sm font-regular" } as const;

/** One choice out of a few, side by side; arrow keys move between them. */
export function Segments<T extends string>(props: {
  label: string;
  /** `accent` shows the option in the accent colour while it's on */
  options: { value: T; name: ReactNode; accent?: boolean }[];
  value: T;
  onChange: (value: T) => void;
  compact?: boolean;
  /** Spreads the options evenly across the container's width */
  fill?: boolean;
}) {
  return (
    <ToggleButtonGroup
      aria-label={props.label}
      selectionMode="single"
      disallowEmptySelection
      selectedKeys={[props.value]}
      onSelectionChange={(keys) => {
        const picked = props.options.find((option) => keys.has(option.value));
        if (picked) props.onChange(picked.value);
      }}
      className={classes(TRACK, props.fill && "self-stretch")}
    >
      {props.options.map(({ value, name, accent }) => (
        <ToggleButton
          key={value}
          id={value}
          className={classes(
            SEGMENT,
            SEGMENT_SIZE[props.compact ? "compact" : "normal"],
            props.fill && "flex-1",
            "text-muted",
            accent ? "data-selected:bg-accent data-selected:text-accent-ink" : "data-selected:bg-selected data-selected:text-ink",
          )}
        >
          {name}
        </ToggleButton>
      ))}
    </ToggleButtonGroup>
  );
}

/** Segments that go to pages, such as a page's tabs. */
export function SegmentLinks({ label, links }: { label: string; links: { to: string; name: ReactNode; end?: boolean }[] }) {
  return (
    <nav aria-label={label} className={TRACK}>
      {links.map(({ to, name, end }) => (
        <NavLink key={to} to={to} end={end} className={classes(SEGMENT, SEGMENT_SIZE.compact, "text-muted aria-[current=page]:bg-selected aria-[current=page]:text-ink")}>
          {name}
        </NavLink>
      ))}
    </nav>
  );
}
