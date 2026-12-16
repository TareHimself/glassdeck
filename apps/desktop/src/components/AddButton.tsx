import type { ButtonHTMLAttributes } from "react";
import { Link } from "react-router";
import { classes } from "./classes";
import styles from "./AddButton.module.css";

const PLUS = (
  <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8">
    <path d="M8 3v10M3 8h10" />
  </svg>
);

export function AddButton({ className, ...props }: ButtonHTMLAttributes<HTMLButtonElement> & { "aria-label": string }) {
  return (
    <button type="button" className={classes(styles.add, className)} {...props}>
      {PLUS}
    </button>
  );
}

export function AddLink({ to, label }: { to: string; label: string }) {
  return (
    <Link className={styles.add} aria-label={label} to={to}>
      {PLUS}
    </Link>
  );
}
