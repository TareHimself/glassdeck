import type { ReactNode } from "react";
import { Group, Paper, Title } from "@mantine/core";
import themeClasses from "../theme.module.css";
import { classes } from "./classes";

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
    <Paper component="section" aria-label={label} p={list ? 8 : 16} data-list={list || undefined} className={classes(themeClasses.card, className)}>
      {(title || side) && (
        <Group justify="space-between" gap="sm" wrap="nowrap" className={themeClasses.cardHead}>
          {title && (
            <Title order={2} className={themeClasses.sectionTitle}>
              {title}
            </Title>
          )}
          {side}
        </Group>
      )}
      {children}
    </Paper>
  );
}
