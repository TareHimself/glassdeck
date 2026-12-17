import type { ReactElement } from "react";
import { Tooltip as MantineTooltip } from "@mantine/core";

/** Shows `label` on `side` of `children` on hover or keyboard focus, lined up with their `align` edge. */
export function Tooltip({ label, align = "start", side = "bottom", children }: { label: string; align?: "start" | "end"; side?: "top" | "bottom"; children: ReactElement }) {
  return (
    <MantineTooltip label={label} position={`${side}-${align}`} events={{ hover: true, focus: true, touch: false }}>
      {children}
    </MantineTooltip>
  );
}
