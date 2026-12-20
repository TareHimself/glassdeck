import styles from "./Loading.module.css";

export function Spinner({ size = "large" }: { size?: "small" | "large" }) {
  return <span className={styles.spinner} data-size={size} aria-hidden="true" />;
}

/** Over a preview while something for it loads: a spinner and what's happening. */
export function Loading({ label }: { label: string }) {
  return (
    <div className={styles.overlay} role="status">
      <Spinner />
      {label}
    </div>
  );
}
