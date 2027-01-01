import { useEffect, useState } from "react";
import { commands, type KeySetOptions, type Layer, type LibraryError, type OptionsPanel, type Placed, type Value } from "../bindings";
import { optionsOf } from "../keyLayers";
import { describeLibraryError } from "../libraryErrors";
import { t } from "../texts";
import { OptionControls } from "./OptionControls";
import { Problem } from "./Problem";

type Asked = KeySetOptions | LibraryError;

/** Each of the layer's key sets' options with this layer's values, and the picked key's with its own. */
export type LayerOptions = Record<string, Asked>;

export function useLayerOptions(sets: Layer["sets"], picked: Placed | undefined): LayerOptions {
  const [shown, setShown] = useState<LayerOptions>({});
  const asked = JSON.stringify([sets, picked ?? null]);
  useEffect(() => {
    let stale = false;
    const [sets, key] = JSON.parse(asked) as [Layer["sets"], Placed | null];
    void Promise.all(
      Object.entries(sets).map(async ([setId, values]) => {
        const mine = key?.set === setId ? key : null;
        const result = await commands.keySetOptions(setId, values, mine?.id ?? null, mine ? optionsOf(mine) : {});
        return [setId, result.status === "ok" ? result.data : result.error] as const;
      }),
    ).then((entries) => {
      if (!stale) setShown(Object.fromEntries(entries));
    });
    return () => {
      stale = true;
    };
  }, [asked]);
  return shown;
}

const NO_SECRETS = () => {
  throw new Error("a key set can't have secrets");
};

const isOptions = (asked: Asked | undefined): asked is KeySetOptions => !!asked && "set" in asked;
const shows = (panel: OptionsPanel) => panel.state === "failed" || (panel.state === "ready" && panel.items.length > 0);

/** Whether a key set has options to show, or a reason why they can't be. */
export function hasSetOptions(asked: Asked | undefined): boolean {
  return !isOptions(asked) || shows(asked.set);
}

/** The options of a key set, or of the picked key from it. */
export function LayerOptionControls({ asked, of, chosen, onChange }: { asked: Asked | undefined; of: "set" | "key"; chosen: Record<string, Value>; onChange: (path: string, value: Value) => void }) {
  if (!asked) return null;
  if (!isOptions(asked)) return <Problem>{describeLibraryError(asked)}</Problem>;
  const panel = asked[of];
  if (!shows(panel)) return null;
  if (panel.state === "failed") return <Problem>{t("errors.optionsUnreadable")}</Problem>;
  return <OptionControls layout={of === "key" ? "stacked" : "rows"} items={panel.items} chosen={chosen} onChange={onChange} onSecret={NO_SECRETS} />;
}
