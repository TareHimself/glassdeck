import type { ComponentProps, ReactNode } from "react";
import { Input as MantineInput, Stack } from "@mantine/core";
import themeClasses from "../theme.module.css";

export type InputVariant = "plain" | "mono" | "search" | "inline";

export function Input({ variant = "plain", size: _size, ...rest }: ComponentProps<"input"> & { variant?: InputVariant }) {
  return <MantineInput component="input" data-kind={variant} {...rest} />;
}

export function Field({ label, htmlFor, children }: { label: string; htmlFor: string; children: ReactNode }) {
  return (
    <Stack gap={6} maw={440}>
      <MantineInput.Label htmlFor={htmlFor} className={themeClasses.fieldLabel}>
        {label}
      </MantineInput.Label>
      {children}
    </Stack>
  );
}
