import { Button, createTheme, Paper, SegmentedControl, type CSSVariablesResolver, type MantineColorsTuple } from "@mantine/core";
import tokens from "./tokens.json";
import { tokenVariables } from "./tokenVariables";

const px = (n: number) => `${n}px`;
const scale = (values: Record<string, number>) => Object.fromEntries(Object.entries(values).map(([k, v]) => [k, px(v)]));

export const theme = createTheme({
  primaryColor: "accent",
  primaryShade: 6,
  colors: {
    accent: tokens.accentShades as unknown as MantineColorsTuple,
    dark: tokens.darkShades.map((name) => tokens.color[name as keyof typeof tokens.color]) as unknown as MantineColorsTuple,
  },
  fontFamily: tokens.font.body,
  fontFamilyMonospace: tokens.font.mono,
  headings: { fontFamily: tokens.font.body, fontWeight: "700" },
  fontSizes: scale(tokens.fontSize),
  lineHeights: { xs: String(tokens.lineHeight), sm: String(tokens.lineHeight), md: String(tokens.lineHeight), lg: String(tokens.lineHeight), xl: String(tokens.lineHeight) },
  radius: scale(tokens.radius),
  defaultRadius: "lg",
  spacing: scale(tokens.space),
  cursorType: "pointer",
  components: {
    Button: Button.extend({
      defaultProps: { size: "md", variant: "default" },
      vars: (_theme, props) => ({
        root: {
          "--button-height": px(props.size === "sm" ? tokens.controlHeight.sm : tokens.controlHeight.md),
          ...(props.variant === "filled" ? { "--button-color": tokens.color["accent-ink"] } : {}),
        },
      }),
    }),
    Paper: Paper.extend({ defaultProps: { radius: "xl", withBorder: true, p: "lg" } }),
    SegmentedControl: SegmentedControl.extend({ defaultProps: { radius: "lg" } }),
  },
});

export const cssVariablesResolver: CSSVariablesResolver = () => ({
  variables: tokenVariables(tokens),
  light: {},
  dark: {
    "--mantine-color-body": tokens.color.bg,
    "--mantine-color-text": tokens.color.ink,
    "--mantine-color-dimmed": tokens.color.muted,
    "--mantine-color-placeholder": tokens.color.faint,
    "--mantine-color-default": tokens.color.surface,
    "--mantine-color-default-hover": tokens.color.raised,
    "--mantine-color-default-color": tokens.color.ink,
    "--mantine-color-default-border": tokens.color["line-strong"],
    "--mantine-color-anchor": tokens.color["accent-soft"],
  },
});
