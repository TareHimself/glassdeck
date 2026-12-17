import type { HTMLAttributes } from "react";
import { Badge } from "@mantine/core";

export type TagTone = "plain" | "host" | "active" | "script" | "shader";

export function Tag({ tone = "plain", color: _color, ...rest }: HTMLAttributes<HTMLSpanElement> & { tone?: TagTone }) {
  return <Badge component="span" data-tone={tone} {...rest} />;
}
