import type { ReactNode } from "react";
import { Inline, SegmentLinks, Title } from "../ui";
import { t } from "../texts";

export const KEY_LAYERS_PATH = "/key-layers";

/** The Overview's title, its Layout and Key layers tabs, and the tab's actions at the end. */
export function OverviewHeader({ actions }: { actions?: ReactNode }) {
  return (
    <Inline gap="lg" wrap as="header">
      <Title>{t("common.overview")}</Title>
      <SegmentLinks
        label={t("common.overview")}
        links={[
          { to: "/", name: t("overview.layout"), end: true },
          { to: KEY_LAYERS_PATH, name: t("common.keyLayers") },
        ]}
      />
      <div className="flex-1" />
      {actions}
    </Inline>
  );
}
