import type { ReactNode } from "react";
import { RouterProvider } from "react-aria-components";
import { useNavigate, type NavigateOptions } from "react-router";

declare module "react-aria-components" {
  interface RouterConfig {
    routerOptions: Pick<NavigateOptions, "state" | "replace">;
  }
}

/** Lets links inside React Aria widgets, such as a menu's, move within the app instead of reloading it. */
export function UiRouter({ children }: { children: ReactNode }) {
  const navigate = useNavigate();
  return <RouterProvider navigate={(to, options) => void navigate(to, options)}>{children}</RouterProvider>;
}
