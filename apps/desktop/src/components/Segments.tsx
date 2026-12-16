import type { ReactNode } from "react";
import { ToggleGroup } from "radix-ui";
import { NavLink } from "react-router";
import styles from "./Segments.module.css";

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
    <ToggleGroup.Root
      type="single"
      aria-label={props.label}
      className={styles.segments}
      data-compact={props.compact || undefined}
      data-fill={props.fill || undefined}
      value={props.value}
      onValueChange={(value) => {
        const picked = props.options.find((option) => option.value === value);
        if (picked) props.onChange(picked.value);
      }}
    >
      {props.options.map(({ value, name, accent }) => (
        <ToggleGroup.Item key={value} value={value} className={styles.segment} data-accent={accent || undefined}>
          {name}
        </ToggleGroup.Item>
      ))}
    </ToggleGroup.Root>
  );
}

/** Segments that go to pages, such as a page's tabs */
export function SegmentLinks({ label, links }: { label: string; links: { to: string; name: ReactNode; end?: boolean }[] }) {
  return (
    <nav aria-label={label} className={styles.segments} data-compact>
      {links.map(({ to, name, end }) => (
        <NavLink key={to} to={to} end={end} className={styles.segment}>
          {name}
        </NavLink>
      ))}
    </nav>
  );
}
