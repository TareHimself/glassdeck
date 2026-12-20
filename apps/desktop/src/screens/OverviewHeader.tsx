import type { ReactNode } from "react";
import { Inline, SegmentLinks, Title } from "../ui";

export const KEY_LAYERS_PATH = "/key-layers";

/** The Overview's title, its Layout and Key layers tabs, and the tab's actions at the end. */
export function OverviewHeader({ actions }: { actions?: ReactNode }) {
  return (
    <Inline gap="lg" wrap as="header">
      <Title>Overview</Title>
      <SegmentLinks
        label="Overview"
        links={[
          { to: "/", name: "Layout", end: true },
          { to: KEY_LAYERS_PATH, name: "Key layers" },
        ]}
      />
      <div className="flex-1" />
      {actions}
    </Inline>
  );
}
