import type { HTMLAttributes } from "react";
import { classes } from "./classes";

export type TagTone = "plain" | "host" | "active" | "script" | "shader";

const TONE: Record<TagTone, string> = {
  plain: "bg-tag text-ink px-sm py-xs",
  host: "bg-tag-host text-tag-host-ink h-[22px] w-[26px] p-0",
  active: "bg-tag-active text-tag-active-ink px-sm py-xs",
  script: "bg-tag-script text-tag-script-ink px-sm py-xs",
  shader: "bg-tag-shader text-tag-shader-ink px-sm py-xs",
};

export function Tag({ tone = "plain", className, ...rest }: HTMLAttributes<HTMLSpanElement> & { tone?: TagTone }) {
  return <span data-tone={tone} className={classes("inline-flex shrink-0 items-center justify-center rounded-round text-xs leading-normal font-regular", TONE[tone], className)} {...rest} />;
}
