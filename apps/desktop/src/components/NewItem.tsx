import type { ComponentProps, ReactNode } from "react";
import { Stack, Text } from "@mantine/core";
import { classes } from "./classes";
import styles from "./NewItem.module.css";

/** A New dialog's preview on the left and its fields on the right, stacking when narrow. */
export function NewItemColumns({ preview, children }: { preview: ReactNode; children: ReactNode }) {
  return (
    <div className={styles.columns}>
      <div className={styles.preview}>{preview}</div>
      <Stack gap="lg" className={styles.form}>
        {children}
      </Stack>
    </div>
  );
}

/** The id a new item gets from its title. */
export function ItemId({ children }: { children: ReactNode }) {
  return (
    <Text ff="monospace" fz="xs" c="dimmed" className={styles.id}>
      {children}
    </Text>
  );
}

/** The framed 16:9 area a new background or effect is previewed in. */
export function PreviewStage({ className, wallpaper, ...rest }: ComponentProps<"div"> & { wallpaper?: boolean }) {
  return <div className={classes(styles.stage, wallpaper && styles.wallpaper, className)} {...rest} />;
}

export const newItemClass = { fill: styles.fill, strip: styles.strip, sizes: styles.sizes, bound: styles.bound, box: styles.box };
