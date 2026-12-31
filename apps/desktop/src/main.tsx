import "./layers.css";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { createBrowserRouter, Outlet, RouterProvider } from "react-router";
import { BareLayout, Layout } from "./Layout";
import { followApplyRequests } from "./applyRequest";
import { ApplyRequestDialog } from "./components/ApplyRequestDialog";
import { QuitDialog } from "./components/QuitDialog";
import { followGlassdeckd } from "./glassdeckd";
import { followImports } from "./imports";
import { followKeyboard } from "./keyboard";
import { followUpdates } from "./keyboardUpdate";
import { followQuitting } from "./quit";
import { Backgrounds, ChooseBackground } from "./screens/Backgrounds";
import { ChooseEffect, Effects } from "./screens/Effects";
import { Keyboard } from "./screens/Keyboard";
import { KeyActuation } from "./screens/KeyActuation";
import { Overview } from "./screens/Overview";
import { ChooseKeySet, KeySets } from "./screens/KeySets";
import { KeySetPage } from "./screens/KeySetPage";
import { LayerEditor } from "./screens/LayerEditor";
import { ChooseLayer, Layers } from "./screens/Layers";
import { Settings } from "./screens/Settings";
import { AddWidget, Widgets } from "./screens/Widgets";
import "@fontsource-variable/inter";
import "@fontsource-variable/jetbrains-mono";
import "./theme.css";
import "./ui/index.css";
import { UiRouter } from "./ui";

/** The editors bring Monaco, the biggest part of the app, so they load the first time one opens. */
const editors = {
  widget: async () => ({ Component: (await import("./screens/WidgetEditor")).WidgetEditor }),
  background: async () => ({ Component: (await import("./screens/BackgroundEditor")).BackgroundEditor }),
  effect: async () => ({ Component: (await import("./screens/EffectEditor")).EffectEditor }),
  keySet: async () => ({ Component: (await import("./screens/KeySetEditor")).KeySetEditor }),
  layerScript: async () => ({ Component: (await import("./screens/LayerScriptEditor")).LayerScriptEditor }),
  controller: async () => ({ Component: (await import("./screens/ControllerEditor")).ControllerEditor }),
};

/** Every component in every state, for the screenshot tests; only in mock mode. */
const stories =
  import.meta.env.MODE === "mock"
    ? [
        { path: "stories", lazy: async () => ({ Component: (await import("./ui/stories/Stories")).Stories }) },
        { path: "stories/dialog", lazy: async () => ({ Component: (await import("./ui/stories/Stories")).DialogStories }) },
      ]
    : [];

const router = createBrowserRouter([
  {
    element: (
      <UiRouter>
        <Outlet />
      </UiRouter>
    ),
    children: [
      {
        element: <Layout />,
        children: [
          { element: <Overview />, children: [{ index: true, element: null }, { path: "key-layers", element: null }] },
          { path: "widgets", element: <Widgets /> },
          { path: "backgrounds", element: <Backgrounds /> },
          { path: "effects", element: <Effects /> },
          { path: "layers", element: <Layers /> },
          { path: "key-sets", element: <KeySets /> },
          { path: "key-sets/:id/keys", element: <KeySetPage /> },
          { path: "keyboard", element: <Keyboard /> },
          { path: "keyboard/actuation", element: <KeyActuation /> },
          { path: "settings", element: <Settings /> },
        ],
      },
      {
        element: <BareLayout />,
        children: [
          { path: "widgets/:id", lazy: editors.widget },
          { path: "backgrounds/:id", lazy: editors.background },
          { path: "effects/:id", lazy: editors.effect },
          { path: "layers/new", element: <LayerEditor /> },
          { path: "layers/:id", element: <LayerEditor /> },
          { path: "layers/:id/script", lazy: editors.layerScript },
          { path: "key-sets/:id", lazy: editors.keySet },
          { path: "controllers/:id", lazy: editors.controller },
          { path: "choose/background", element: <ChooseBackground /> },
          { path: "choose/widget", element: <AddWidget /> },
          { path: "choose/effect", element: <ChooseEffect /> },
          { path: "choose/key-set", element: <ChooseKeySet /> },
          { path: "choose/layer", element: <ChooseLayer /> },
        ],
      },
      ...stories,
    ],
  },
]);

if (import.meta.env.MODE === "mock") {
  const { installMockBackend } = await import("./mock/backend");
  installMockBackend();
}

followGlassdeckd().catch((error: unknown) => {
  console.error("following glassdeckd", error);
});

followKeyboard().catch((error: unknown) => {
  console.error("following the keyboard", error);
});

followUpdates().catch((error: unknown) => {
  console.error("following keyboard updates", error);
});

followImports().catch((error: unknown) => {
  console.error("following imports", error);
});

followQuitting().catch((error: unknown) => {
  console.error("following what quitting waits for", error);
});

followApplyRequests().catch((error: unknown) => {
  console.error("following what an AI asks to apply", error);
});

const root = document.getElementById("root");
if (!root) {
  throw new Error("index.html has no #root");
}

createRoot(root).render(
  <StrictMode>
      <RouterProvider router={router} />
      <ApplyRequestDialog toOverview={() => void router.navigate("/")} />
      <QuitDialog />
  </StrictMode>,
);
