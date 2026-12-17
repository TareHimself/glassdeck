import type { ReactNode } from "react";
import { SegmentedControl } from "@mantine/core";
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
  const accent = props.options.find((option) => option.value === props.value)?.accent ?? false;
  return (
    <SegmentedControl
      aria-label={props.label}
      data-compact={props.compact || undefined}
      data-fill={props.fill || undefined}
      data-accent={accent || undefined}
      fullWidth={props.fill}
      color={accent ? "accent" : undefined}
      value={props.value}
      onChange={(value) => {
        const picked = props.options.find((option) => option.value === value);
        if (picked) props.onChange(picked.value);
      }}
      data={props.options.map(({ value, name }) => ({ value, label: name }))}
    />
  );
}

/** Segments that go to pages, such as a page's tabs */
export function SegmentLinks({ label, links }: { label: string; links: { to: string; name: ReactNode; end?: boolean }[] }) {
  return (
    <nav aria-label={label} className={styles.links}>
      {links.map(({ to, name, end }) => (
        <NavLink key={to} to={to} end={end} className={styles.link}>
          {name}
        </NavLink>
      ))}
    </nav>
  );
}
