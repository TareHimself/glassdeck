import i18next from "i18next";
import { en } from "./en";

declare module "i18next" {
  interface CustomTypeOptions {
    resources: { translation: typeof en };
    strictKeyChecks: true;
  }
}

void i18next.init({
  lng: "en",
  resources: { en: { translation: en } },
  // Texts are read while modules load, so they have to be there right away
  initAsync: false,
  // React escapes what it shows
  interpolation: { escapeValue: false },
});

export const t = i18next.t;
