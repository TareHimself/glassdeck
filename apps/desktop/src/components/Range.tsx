import type { InputHTMLAttributes } from "react";
import styles from "./Range.module.css";
import { classes } from "./classes";

/** The browser's slider in the accent colour. */
export function Range({ className, ...rest }: Omit<InputHTMLAttributes<HTMLInputElement>, "type">) {
  return <input type="range" className={classes(styles.range, className)} {...rest} />;
}
