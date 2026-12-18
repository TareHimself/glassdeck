import { useEffect, useState } from "react";
import { Box, Group, Paper, Stack, Text } from "@mantine/core";
import { CloseBox } from "../components/AddButton";
import { commands, type BackgroundSummary, type OptionsPanel, type Value } from "../bindings";
import { Button } from "../components/Button";
import { BackgroundThumb, thumbClass } from "../components/Thumbs";
import { OptionControls, type Chosen } from "../components/OptionControls";
import { chooseSecret, useSecrets } from "../secrets";

const CONFIG_SCRIPT = "config.luau";

/** The canvas background's `config.luau`, or null when it has none (or isn't a canvas). */
export function useBackgroundOptionsSource(background: Pick<BackgroundSummary, "id" | "kind">): string | null {
  const [source, setSource] = useState<string | null>(null);
  useEffect(() => {
    setSource(null);
    if (background.kind !== "canvas") return;
    let current = true;
    void commands.readCanvas(background.id).then((result) => {
      if (!current || result.status === "error") return;
      const text = result.data.files.find((f) => f.name === CONFIG_SCRIPT)?.text ?? "";
      setSource(text.trim() ? text : null);
    });
    return () => {
      current = false;
    };
  }, [background.id, background.kind]);
  return source;
}

/**
 * The background's options, in place of the Overview's right column. Changes go into the draft at once,
 * so the preview repaints as they're made.
 */
export function BackgroundOptionsDrawer({
  background,
  source,
  chosen,
  onChange,
  onClose,
}: {
  background: BackgroundSummary;
  source: string;
  chosen: Chosen;
  onChange: (chosen: Chosen) => void;
  onClose: () => void;
}) {
  const [panel, setPanel] = useState<OptionsPanel | null>(null);
  const chosenKey = JSON.stringify(chosen);
  const secretsChosen = useSecrets((s) => s.chosen);
  useEffect(() => {
    let current = true;
    void commands.widgetOptions(background.id, source, chosen).then((p) => current && setPanel(p));
    return () => {
      current = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [source, chosenKey, secretsChosen]);

  return (
    <Paper component="section" p={0} aria-label={`${background.title} options`} style={{ borderColor: "var(--line-strong)", boxShadow: "var(--shadow-drawer)" }}>
      <Group gap="md" wrap="nowrap" px="lg" py="lg" style={{ borderBottom: "1px solid var(--line)" }}>
        <BackgroundThumb className={thumbClass.small} background={background} values={chosen} />
        <Stack gap={0} flex={1} miw={0}>
          <Text fw={600}>{background.title}</Text>
          <Text fz="xs" c="dimmed">
            Background options
          </Text>
        </Stack>
        <CloseBox onClick={onClose} />
      </Group>
      <Box px="lg" pt="md" pb="lg">
        {panel?.state === "failed" && (
          <Text fz="sm" c="var(--danger)">
            {panel.reason}
          </Text>
        )}
        {panel?.state === "ready" && (
          <OptionControls
            items={panel.items}
            chosen={chosen}
            marks
            foldable
            onChange={(path: string, value: Value) => onChange({ ...chosen, [path]: value })}
            onSecret={(path, value) => void chooseSecret(background.id, path, value)}
          />
        )}
      </Box>
      <Group gap="sm" px="lg" py="md" style={{ borderTop: "1px solid var(--line)" }}>
        <Button onClick={() => onChange({})}>Reset to defaults</Button>
        <Box flex={1} />
        <Button variant="primary" onClick={onClose}>
          Done
        </Button>
      </Group>
    </Paper>
  );
}
