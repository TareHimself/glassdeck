import type { ReactNode } from "react";
import { Group, Paper, Title } from "@mantine/core";
import themeClasses from "../theme.module.css";
import { classes } from "./classes";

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
    <Paper component="section" aria-label={label} className={classes(themeClasses.card, className)}>
      {(title || side) && (
        <Group justify="space-between" gap="sm" mih={20} wrap="nowrap">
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
