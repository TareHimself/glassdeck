import type { ReactNode } from "react";
import { classes } from "./classes";
import styles from "./Card.module.css";

export function Card({
  title,
  side,
  label,
  className,
  children,
}: {
  title?: ReactNode;
  /** Shown at the right of the title, such as a button or a note */
  side?: ReactNode;
  label?: string;
  className?: string;
  children?: ReactNode;
}) {
  return (
    <section aria-label={label} className={classes(styles.card, className)}>
      {(title || side) && (
        <div className={styles.head}>
          {title && <h2 className={styles.title}>{title}</h2>}
          {side}
        </div>
      )}
      {children}
    </section>
  );
}
