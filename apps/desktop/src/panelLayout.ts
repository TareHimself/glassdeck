import { useEffect, useState } from "react";
import { commands, type PanelLayout } from "./bindings";

/** Where the keyboard's keys and widget area are, once the app has answered. */
export function usePanelLayout(): PanelLayout | null {
  const [layout, setLayout] = useState<PanelLayout | null>(null);
  useEffect(() => {
    void commands.panelLayout().then(setLayout);
  }, []);
  return layout;
}
