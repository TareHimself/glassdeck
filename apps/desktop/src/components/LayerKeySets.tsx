import { useState } from "react";
import type { KeySetSummary, Layer, Value } from "../bindings";
import { setTitle, useFaces } from "../keyLayers";
import { AddIcon } from "../icons";
import { Button, Text } from "../ui";
import { KeyChip, layerClass, SetRow, SetSettings } from "./LayerEditorParts";
import { hasSetOptions, LayerOptionControls, type LayerOptions } from "./LayerOptions";
import { t } from "../texts";

const ALL_KEYS = "all";

type Props = {
  used: Layer["sets"];
  sets: KeySetSummary[];
  options: LayerOptions;
  /** The set whose keys show at first, such as one that was just added */
  startWith: string | null;
  /** Whether the keys can be dragged onto the keyboard */
  canPlace: boolean;
  onAdd: () => void;
  onRemove: (setId: string) => void;
  onOption: (setId: string, path: string, value: Value) => void;
};

/** The key sets a layer uses, and their keys to drag onto the keyboard. */
export function LayerKeySets({ used, sets, options, startWith, canPlace, onAdd, onRemove, onOption }: Props) {
  const [filter, setFilter] = useState(startWith ?? ALL_KEYS);
  const [settingsFor, setSettingsFor] = useState<string | null>(null);
  const faceOf = useFaces(sets);
  const usedIds = Object.keys(used);
  const keysIn = (setId: string) => sets.find((s) => s.id === setId)?.keys ?? [];
  const openSettings = settingsFor && settingsFor in used ? settingsFor : null;
  const palette = usedIds.filter((setId) => filter === ALL_KEYS || filter === setId).flatMap((setId) => keysIn(setId).map((key) => ({ setId, key })));

  return (
    <section aria-label={t("layerEditor.keySetsInThisLayer")} className={layerClass.sets}>
      <div className={layerClass.setList}>
        <div className={layerClass.setRows}>
          <SetRow name={t("layerEditor.allKeys")} count={usedIds.reduce((n, setId) => n + keysIn(setId).length, 0)} on={filter === ALL_KEYS} onPick={() => setFilter(ALL_KEYS)} settings={null} onRemove={null} />
          {usedIds.map((setId) => (
            <SetRow
              key={setId}
              name={setTitle(sets, setId)}
              count={keysIn(setId).length}
              on={filter === setId}
              onPick={() => setFilter(setId)}
              settings={hasSetOptions(options[setId]) ? { open: openSettings === setId, onToggle: () => setSettingsFor(openSettings === setId ? null : setId) } : null}
              onRemove={() => {
                onRemove(setId);
                setFilter(ALL_KEYS);
              }}
            />
          ))}
        </div>
        <div className={layerClass.addSet}>
          <Button size="sm" onClick={onAdd}>
            <AddIcon />
            {t("layerEditor.addKeySet")}
          </Button>
        </div>
      </div>
      {openSettings ? (
        <SetSettings name={setTitle(sets, openSettings)} onDone={() => setSettingsFor(null)}>
          <LayerOptionControls asked={options[openSettings]} of="set" chosen={used[openSettings] ?? {}} onChange={(path, value) => onOption(openSettings, path, value)} />
        </SetSettings>
      ) : (
        <div className={layerClass.palette}>
          {palette.map(({ setId, key }) => (
            <KeyChip key={`${setId}/${key.id}`} chip={{ set: setId, key: key.id }} title={key.title} setName={setTitle(sets, setId)} face={faceOf(setId, key.id)} prevents={key.prevents_default} disabled={!canPlace} />
          ))}
          {palette.length === 0 && (
            <Text size="sm" tone="faint" style={{ gridColumn: "1 / -1" }}>
              {t("layerEditor.addAKeySetToPick")}
            </Text>
          )}
        </div>
      )}
    </section>
  );
}
