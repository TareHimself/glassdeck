import { useState, type ReactNode } from "react";
import {
  Button,
  ButtonRow,
  Card,
  Columns,
  Dialog,
  Field,
  IconButton,
  Input,
  Menu,
  MenuDivider,
  MenuItem,
  MenuLink,
  Progress,
  QuietButton,
  QuietLink,
  RadioRows,
  Range,
  Inline,
  SegmentLinks,
  Segments,
  Select,
  SettingLabel,
  Stack,
  Tag,
  Text,
  Title,
  Tooltip,
  type ButtonSize,
  type ButtonVariant,
  type TextSize,
  type TextTone,
} from "..";

const VARIANTS: ButtonVariant[] = ["primary", "secondary", "quiet", "attention", "danger", "dangerSolid", "saved", "done"];
const SIZES: ButtonSize[] = ["md", "sm", "compact", "row"];
const TEXT_SIZES: TextSize[] = ["xs", "sm", "md", "lg", "xl"];
const TONES: TextTone[] = ["ink", "soft", "muted", "faint", "accent", "ok", "warn", "danger"];

/** One story: a named box the screenshot tests find by its name. */
function Story({ name, children }: { name: string; children: ReactNode }) {
  return (
    <section aria-label={name} data-story={name} className="flex flex-col gap-md rounded-xl border border-line-dashed p-lg">
      <Text size="xs" tone="faint" mono>
        {name}
      </Text>
      {children}
    </section>
  );
}

function SegmentsStory() {
  const [runsOn, setRunsOn] = useState<"keyboard" | "pc">("keyboard");
  const [view, setView] = useState<"grid" | "list" | "tree">("grid");
  const [state, setState] = useState<"off" | "on">("on");
  return (
    <Stack>
      <Segments label="Runs on" value={runsOn} onChange={setRunsOn} options={[{ value: "keyboard", name: "Keyboard" }, { value: "pc", name: "This device" }]} />
      <Segments label="View" compact value={view} onChange={setView} options={[{ value: "grid", name: "Grid" }, { value: "list", name: "List" }, { value: "tree", name: "Tree" }]} />
      <Segments label="State" fill value={state} onChange={setState} options={[{ value: "off", name: "Off" }, { value: "on", name: "On", accent: true }]} />
      <SegmentLinks label="Tabs" links={[{ to: "/stories", name: "Stories", end: true }, { to: "/stories/dialog", name: "Dialog" }]} />
    </Stack>
  );
}

function FormStory() {
  const [font, setFont] = useState("inter");
  const [close, setClose] = useState<"tray" | "quit">("tray");
  return (
    <Stack>
      <Columns cols={2} gap="lg">
        <Field label="Name" htmlFor="story-name">
          <Input id="story-name" defaultValue="Aurora" />
        </Field>
        <Field label="Address" htmlFor="story-address">
          <Input id="story-address" variant="mono" defaultValue="192.168.1.40" />
        </Field>
        <Input variant="search" placeholder="Search widgets" aria-label="Search widgets" />
        <Input variant="compact" aria-invalid defaultValue="Not a number" aria-label="Invalid" />
        <Input variant="code" defaultValue="clock/main.luau" aria-label="Code" />
        <Input variant="inline" defaultValue="Layer name" aria-label="Inline" />
      </Columns>
      <Inline gap="lg">
        <Stack gap="sm" grow>
          <SettingLabel id="story-font-label">Font</SettingLabel>
          <Select labelledBy="story-font-label" value={font} onChange={setFont} options={[{ value: "inter", label: "Inter" }, { value: "mono", label: "JetBrains Mono" }, { value: "", label: "System" }]} />
        </Stack>
        <Stack gap="sm" grow>
          <SettingLabel>Speed</SettingLabel>
          <Range min={0} max={100} defaultValue={40} aria-label="Speed" />
        </Stack>
      </Inline>
      <RadioRows
        label="When the window closes"
        value={close}
        onChange={setClose}
        options={[
          { value: "tray", name: "Keep running in the tray", detail: "Backgrounds and widgets keep updating" },
          { value: "quit", name: "Quit" },
        ]}
      />
    </Stack>
  );
}

function DialogStory() {
  return (
    <Dialog title="Delete Aurora?" width={460} onClose={() => history.back()}>
      <Text tone="muted">The background and its files go to the recycle bin.</Text>
      <ButtonRow>
        <Button onClick={() => history.back()}>Cancel</Button>
        <Button variant="dangerSolid">Delete</Button>
      </ButtonRow>
    </Dialog>
  );
}

export function Stories() {
  return (
    <main className="flex min-h-full flex-col gap-lg bg-bg p-xl text-ink">
      <Title>Components</Title>
      <Story name="buttons">
        {SIZES.map((size) => (
          <Inline key={size} wrap>
            {VARIANTS.map((variant) => (
              <Button key={variant} variant={variant} size={size}>
                {variant}
              </Button>
            ))}
          </Inline>
        ))}
        <Inline wrap>
          <Button disabled>Disabled</Button>
          <Button variant="primary" disabled>
            Disabled
          </Button>
          <Button aria-pressed>Pressed</Button>
          <Button variant="done" disabled>
            Applied
          </Button>
        </Inline>
      </Story>
      <Story name="icon-buttons">
        <Inline>
          <IconButton aria-label="More">⋯</IconButton>
          <IconButton aria-label="Add" look="boxed" size="sm">
            +
          </IconButton>
          <IconButton aria-label="Play" look="boxed" size="md">
            ▶
          </IconButton>
          <IconButton aria-label="Disabled" disabled>
            ⋯
          </IconButton>
        </Inline>
      </Story>
      <Story name="cards">
        <Columns cols={2} gap="md">
          <Card title="Background" side={<Button size="compact">Change</Button>}>
            <Text>Aurora</Text>
            <SegmentsStory />
            <ButtonRow align="start">
              <Button size="compact">Edit</Button>
              <Button size="compact">Options</Button>
            </ButtonRow>
          </Card>
          <Card title="Widgets" list>
            <Text className="px-sm">Clock</Text>
            <Text className="px-sm">Weather</Text>
          </Card>
        </Columns>
      </Story>
      <Story name="segments">
        <SegmentsStory />
      </Story>
      <Story name="text">
        {TEXT_SIZES.map((size) => (
          <Text key={size} size={size}>
            Text {size}
          </Text>
        ))}
        <Inline wrap gap="md">
          {TONES.map((tone) => (
            <Text key={tone} tone={tone}>
              {tone}
            </Text>
          ))}
        </Inline>
        <Title>Page title</Title>
        <Title level={2}>Section title</Title>
        <Text mono>script.every(1, draw)</Text>
        <Inline gap="lg">
          <QuietLink to="/stories">‹ Backgrounds</QuietLink>
          <QuietButton>Back to the list</QuietButton>
        </Inline>
      </Story>
      <Story name="tags">
        <Inline>
          <Tag>Built in</Tag>
          <Tag tone="host">PC</Tag>
          <Tag tone="active">Active</Tag>
          <Tag tone="script">Luau</Tag>
          <Tag tone="shader">Slang</Tag>
        </Inline>
      </Story>
      <Story name="progress">
        <Progress fraction={0.35} label="Converting" />
        <Progress fraction={0.8} tone="ok" label="Installing" />
      </Story>
      <Story name="forms">
        <FormStory />
      </Story>
      <Story name="overlays">
        <Inline gap="md">
          <Menu label="Widget" trigger={<Button>Menu</Button>}>
            <MenuItem>Duplicate</MenuItem>
            <MenuLink to="/stories/dialog">Open dialog</MenuLink>
            <MenuItem disabled>Export</MenuItem>
            <MenuDivider />
            <MenuItem danger>Delete</MenuItem>
          </Menu>
          <Tooltip label="Runs on this PC">
            <Button>Tooltip</Button>
          </Tooltip>
        </Inline>
      </Story>
    </main>
  );
}

export function DialogStories() {
  return (
    <main className="min-h-full bg-bg p-xl">
      <DialogStory />
    </main>
  );
}
