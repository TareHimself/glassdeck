import type { ReactNode } from "react";
import { Tab, TabList, TabPanel, Tabs as AriaTabs } from "react-aria-components";
import { classes } from "./classes";
import { SEGMENT, SEGMENT_PICKED, SEGMENT_SIZE, SEGMENT_TRACK } from "./looks";

/** Tabs that stay in place above one tab's content, which fills the rest and scrolls by itself. */
export function Tabs<T extends string>({ label, tabs, value, onChange }: { label: string; tabs: { value: T; name: ReactNode; disabled?: boolean; content: ReactNode }[]; value: T; onChange: (value: T) => void }) {
  return (
    <AriaTabs
      selectedKey={value}
      onSelectionChange={(key) => {
        const picked = tabs.find((tab) => tab.value === key);
        if (picked) onChange(picked.value);
      }}
      className="flex min-h-0 flex-col gap-xs"
    >
      <TabList aria-label={label} className={classes(SEGMENT_TRACK, "flex-none self-stretch")}>
        {tabs.map((tab) => (
          <Tab key={tab.value} id={tab.value} isDisabled={tab.disabled} className={classes(SEGMENT, SEGMENT_SIZE.compact, SEGMENT_PICKED, "flex-1 outline-none data-focus-visible:outline-2 data-focus-visible:outline-accent data-disabled:cursor-default data-disabled:opacity-40")}>
            {tab.name}
          </Tab>
        ))}
      </TabList>
      {tabs.map((tab) => (
        <TabPanel key={tab.value} id={tab.value} className="flex min-h-0 flex-col gap-xs outline-none">
          {tab.content}
        </TabPanel>
      ))}
    </AriaTabs>
  );
}
