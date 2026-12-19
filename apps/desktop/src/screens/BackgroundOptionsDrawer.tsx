import { useEffect, useState } from "react";
import { CloseBox } from "../components/AddButton";
import { commands, type BackgroundSummary, type OptionsPanel, type Value } from "../bindings";
import { Button, Inline, Stack, Surface, Text } from "../ui";
import { BackgroundThumb, thumbClass } from "../components/Thumbs";
import { OptionControls, type Chosen } from "../components/OptionControls";
import { useChooseSecret, useSecrets } from "../secrets";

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
  const secret = useChooseSecret(background.id);
  useEffect(() => {
    let current = true;
    void commands.widgetOptions(background.id, source, chosen).then((p) => current && setPanel(p));
    return () => {
      current = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [source, chosenKey, secretsChosen]);

  return (
    <Surface as="section" aria-label={`${background.title} options`} style={{ borderColor: "var(--line-strong)", boxShadow: "var(--shadow-drawer)" }}>
      <Inline gap="md" className="px-lg py-lg" style={{ borderBottom: "1px solid var(--line)" }}>
        <BackgroundThumb className={thumbClass.small} background={background} values={chosen} />
        <Stack gap="0" grow>
          <Text weight="semibold">{background.title}</Text>
          <Text size="xs" tone="muted">
            Background options
          </Text>
        </Stack>
        <CloseBox onClick={onClose} />
      </Inline>
      <div className="px-lg pt-md pb-lg">
        {panel?.state === "failed" && (
          <Text size="sm" tone="danger">
            {panel.reason}
          </Text>
        )}
        {secret.problem && (
          <Text size="sm" tone="danger">
            {secret.problem}
          </Text>
        )}
        {panel?.state === "ready" && (
          <OptionControls
            items={panel.items}
            chosen={chosen}
            marks
            foldable
            onChange={(path: string, value: Value) => onChange({ ...chosen, [path]: value })}
            onSecret={secret.choose}
          />
        )}
      </div>
      <Inline gap="sm" wrap className="px-lg py-md" style={{ borderTop: "1px solid var(--line)" }}>
        <Button onClick={() => onChange({})}>Reset to defaults</Button>
        <div className="flex-1" />
        <Button variant="primary" onClick={onClose}>
          Done
        </Button>
      </Inline>
    </Surface>
  );
}
