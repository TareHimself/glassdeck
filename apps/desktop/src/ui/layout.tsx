import type { ComponentProps, ElementType, ReactNode } from "react";
import { classes } from "./classes";

export type Space = "0" | "xs" | "sm" | "md" | "lg" | "xl";

const GAP: Record<Space, string> = { "0": "gap-0", xs: "gap-xs", sm: "gap-sm", md: "gap-md", lg: "gap-lg", xl: "gap-xl" };
const ALIGN = { start: "items-start", center: "items-center", end: "items-end", baseline: "items-baseline", stretch: "items-stretch" } as const;
const JUSTIFY = { start: "justify-start", center: "justify-center", end: "justify-end", between: "justify-between" } as const;

type Box<T extends ElementType> = { as?: T; className?: string; children?: ReactNode } & Omit<ComponentProps<T>, "as" | "className" | "children">;

type FlexProps = {
  gap?: Space;
  align?: keyof typeof ALIGN;
  justify?: keyof typeof JUSTIFY;
  /** Takes the free space along its parent row or column */
  grow?: boolean;
};

/** Children top to bottom, `gap` apart. */
export function Stack<T extends ElementType = "div">({ as, gap = "md", align, justify, grow, className, ...rest }: Box<T> & FlexProps) {
  const Element = as ?? "div";
  return <Element className={classes("flex flex-col", GAP[gap], align && ALIGN[align], justify && JUSTIFY[justify], grow && "min-w-0 flex-1", className)} {...rest} />;
}

/** Children side by side, `gap` apart and centred across; `wrap` lets them flow onto more lines. */
export function Inline<T extends ElementType = "div">({ as, gap = "sm", align = "center", justify, grow, wrap = false, className, ...rest }: Box<T> & FlexProps & { wrap?: boolean }) {
  const Element = as ?? "div";
  return <Element className={classes("flex", wrap ? "flex-wrap" : "flex-nowrap", GAP[gap], ALIGN[align], justify && JUSTIFY[justify], grow && "min-w-0 flex-1", className)} {...rest} />;
}

/** Cards in 1 to 4 columns by the width they have, like the library pages. */
export function CardGrid({ className, children }: { className?: string; children: ReactNode }) {
  return (
    <div className="@container">
      <div className={classes("grid grid-cols-1 gap-md @cards-2:grid-cols-2 @cards-3:grid-cols-3 @cards-4:grid-cols-4", className)}>{children}</div>
    </div>
  );
}

/** Equal columns, `cols` across. */
export function Columns({ cols, gap = "sm", className, children }: { cols: 2 | 3 | 4; gap?: Space; className?: string; children: ReactNode }) {
  const COLS = { 2: "grid-cols-2", 3: "grid-cols-3", 4: "grid-cols-4" } as const;
  return <div className={classes("grid", COLS[cols], GAP[gap], className)}>{children}</div>;
}
