import type { ReactNode } from "react";
import { ToggleButton, ToggleButtonGroup } from "react-aria-components";
import { NavLink } from "react-router";
import { classes } from "./classes";
import { SEGMENT, SEGMENT_CURRENT_PAGE, SEGMENT_PICKED, SEGMENT_PICKED_ACCENT, SEGMENT_SIZE, SEGMENT_TRACK } from "./looks";

/** One choice out of a few, side by side; arrow keys move between them. */
export function Segments<T extends string>(props: {
  label: string;
  /** `accent` shows the option in the accent colour while it's on */
  options: { value: T; name: ReactNode; accent?: boolean; data?: Record<`data-${string}`, string | undefined> }[];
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
      className={classes(SEGMENT_TRACK, props.fill && "self-stretch")}
    >
      {props.options.map(({ value, name, accent, data }) => (
        <ToggleButton
          key={value}
          id={value}
          {...data}
          className={classes(
            SEGMENT,
            SEGMENT_SIZE[props.compact ? "compact" : "normal"],
            props.fill && "flex-1",
            accent ? SEGMENT_PICKED_ACCENT : SEGMENT_PICKED,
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
    <nav aria-label={label} className={SEGMENT_TRACK}>
      {links.map(({ to, name, end }) => (
        <NavLink key={to} to={to} end={end} className={classes(SEGMENT, SEGMENT_SIZE.compact, SEGMENT_CURRENT_PAGE)}>
          {name}
        </NavLink>
      ))}
    </nav>
  );
}
