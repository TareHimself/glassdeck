import type { KeySetSummary, Placed, Value } from "../bindings";
import { keyOf, optionsOf, setTitle, type Face } from "../keyLayers";
import { Button, Inline, Stack, Text } from "../ui";
import { KeyIcon } from "./LayerEditorParts";
import { LayerOptionControls, type LayerOptions } from "./LayerOptions";
import { t } from "../texts";

type Props = { placed: Placed; sets: KeySetSummary[]; face: Face | null; options: LayerOptions; subLayer: string; onOption: (path: string, value: Value) => void; onRemove: () => void };

/** What a sub-layer puts on the picked key. */
export function PlacedKeyTab({ placed, sets, face, options, subLayer, onOption, onRemove }: Props) {
  const key = keyOf(sets, placed.set, placed.id)?.key;
  const title = key?.title ?? placed.id;
  return (
    <Stack gap="md" className="min-h-0 overflow-y-auto p-sm">
      <Inline gap="md">
        <KeyIcon face={face} title={title} size="big" />
        <div className="flex-1 min-w-0">
          <Text weight="medium">{title}</Text>
          <Text size="xs" tone="muted">
            {setTitle(sets, placed.set)}
          </Text>
        </div>
      </Inline>
      <Inline gap="md" wrap justify="between" className="text-sm">
        <Text as="span" inherit tone="muted">
          {t("layerEditor.defaultAction")}
        </Text>
        <Text as="span" inherit weight="medium" className={key?.prevents_default ? "text-prevents" : undefined}>
          {key?.prevents_default ? t("layerEditor.prevented") : t("layerEditor.sent")}
        </Text>
      </Inline>
      <LayerOptionControls asked={options[placed.set]} of="key" chosen={optionsOf(placed)} onChange={onOption} />
      <Button variant="danger" size="compact" onClick={onRemove}>
        {t("layerEditor.removeFrom", { subLayer })}
      </Button>
    </Stack>
  );
}
