import type { ComponentProps, ElementType, ReactNode } from "react";
import { classes } from "./classes";
import { SectionTitle } from "./text";

/** The card's own box: a raised surface with its border, without layout. */
export const surfaceClass = "rounded-xl border border-line bg-surface";

export function Card({
  title,
  side,
  label,
  list = false,
  className,
  children,
}: {
  title?: ReactNode;
  /** Shown at the right of the title, such as a button or a note */
  side?: ReactNode;
  label?: string;
  /** A tight card for a list of rows, which bring their own padding */
  list?: boolean;
  className?: string;
  children?: ReactNode;
}) {
  return (
    <section aria-label={label} className={classes(surfaceClass, "relative flex flex-col", list ? "gap-xs p-sm" : "gap-md p-lg", className)}>
      {(title || side) && (
        <div className={classes("flex flex-nowrap items-center justify-between gap-sm", list && "pb-xs pl-sm")}>
          {title && <SectionTitle>{title}</SectionTitle>}
          {side}
        </div>
      )}
      {children}
    </section>
  );
}

/** A plain surface for content that lays itself out, such as a list of rows. */
export function Surface<T extends ElementType = "div">({ as, className, ...rest }: { as?: T; className?: string } & Omit<ComponentProps<T>, "as" | "className">) {
  const Element = as ?? "div";
  return <Element className={classes(surfaceClass, className)} {...rest} />;
}
