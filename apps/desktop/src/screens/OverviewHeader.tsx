import type { ReactNode } from "react";
import { Box, Group, Title } from "@mantine/core";
import { SegmentLinks } from "../components/Segments";

export const KEY_LAYERS_PATH = "/key-layers";

/** The Overview's title, its Layout and Key layers tabs, and the tab's actions at the end. */
export function OverviewHeader({ actions }: { actions?: ReactNode }) {
  return (
    <Group component="header" gap="lg">
      <Title order={1}>Overview</Title>
      <SegmentLinks
        label="Overview"
        links={[
          { to: "/", name: "Layout", end: true },
          { to: KEY_LAYERS_PATH, name: "Key layers" },
        ]}
      />
      <Box flex={1} />
      {actions}
    </Group>
  );
}
