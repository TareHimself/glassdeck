import type { ReactNode } from "react";
import { useLocation } from "react-router";
import { Inline, Text, TextLink, Title } from "../ui";
import { t } from "../texts";

/** `state` is what the page it goes back to was opened with. */
export type Back = { to: string; label: string; state?: unknown };

/** Where a page opened from another one goes back to: that page, when the link said so, else `fallback`. */
export function useBack(fallback: Back): Back {
  const state: unknown = useLocation().state;
  if (typeof state === "object" && state !== null && "back" in state) {
    const back: unknown = state.back;
    if (typeof back === "object" && back !== null && "to" in back && "label" in back && typeof back.to === "string" && typeof back.label === "string") {
      return { to: back.to, label: back.label };
    }
  }
  return fallback;
}

/** Link state that makes the opened page's back link return to the Overview. */
export const BACK_TO_OVERVIEW = { back: { to: "/", label: t("common.overview") } satisfies Back };

export function PageHeader(props: { title: ReactNode; back?: Back; id?: string; actions?: ReactNode }) {
  return (
    <Inline gap="md" wrap as="header">
      <div style={{ flex: "1 1 280px" }}>
        {props.back && (
          <TextLink to={props.back.to} state={props.back.state} className="text-sm no-underline">
            ← {props.back.label}
          </TextLink>
        )}
        <Title>{props.title}</Title>
        {props.id && (
          <Text mono size="xs" tone="muted" className="mt-xs">
            {props.id}
          </Text>
        )}
      </div>
      {props.actions}
    </Inline>
  );
}
