import { ProgressBar } from "react-aria-components";
import { classes } from "./classes";

const FILL = { accent: "bg-accent", ok: "bg-ok", warn: "bg-warn", danger: "bg-danger" } as const;

/** A thin bar filled to `fraction`, from 0 to 1. */
export function Progress({ fraction, label, tone = "accent", className }: { fraction: number; label?: string; tone?: keyof typeof FILL; className?: string }) {
  return (
    <ProgressBar aria-label={label} value={Math.round(fraction * 1000) / 10} className={classes("h-[6px] w-full overflow-hidden rounded-xs bg-line", className)}>
      {({ percentage }) => <div className={classes("h-full rounded-xs", FILL[tone])} style={{ width: `${percentage}%` }} />}
    </ProgressBar>
  );
}
