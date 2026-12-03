import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { createBrowserRouter, RouterProvider } from "react-router";
import { BareLayout, Layout } from "./Layout";
import { QuitDialog } from "./components/QuitDialog";
import { followGlassdeckd } from "./glassdeckd";
import { followKeyboard } from "./keyboard";
import { followUpdates } from "./keyboardUpdate";
import { followQuitting } from "./quit";
import { BackgroundEditor } from "./screens/BackgroundEditor";
import { Backgrounds, ChooseBackground } from "./screens/Backgrounds";
import { EffectEditor } from "./screens/EffectEditor";
import { ChooseEffect, Effects } from "./screens/Effects";
import { Keyboard } from "./screens/Keyboard";
import { Overview } from "./screens/Overview";
import { Settings } from "./screens/Settings";
import { WidgetEditor } from "./screens/WidgetEditor";
import { AddWidget, Widgets } from "./screens/Widgets";
import "@fontsource-variable/inter";
import "@fontsource-variable/jetbrains-mono";
import "./monaco";
import "./theme.css";

const router = createBrowserRouter([
  {
    element: <Layout />,
    children: [
      { index: true, element: <Overview /> },
      { path: "widgets", element: <Widgets /> },
      { path: "widgets/:id", element: <WidgetEditor /> },
      { path: "backgrounds", element: <Backgrounds /> },
      { path: "backgrounds/:id", element: <BackgroundEditor /> },
      { path: "effects", element: <Effects /> },
      { path: "effects/:id", element: <EffectEditor /> },
      { path: "keyboard", element: <Keyboard /> },
      { path: "settings", element: <Settings /> },
    ],
  },
  {
    element: <BareLayout />,
    children: [
      { path: "choose/background", element: <ChooseBackground /> },
      { path: "choose/widget", element: <AddWidget /> },
      { path: "choose/effect", element: <ChooseEffect /> },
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

followQuitting().catch((error: unknown) => {
  console.error("following what quitting waits for", error);
});

const root = document.getElementById("root");
if (!root) {
  throw new Error("index.html has no #root");
}

createRoot(root).render(
  <StrictMode>
    <RouterProvider router={router} />
    <QuitDialog />
  </StrictMode>,
);
