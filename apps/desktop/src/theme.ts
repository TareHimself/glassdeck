import { ActionIcon, Badge, RadioCard, RadioIndicator, Select, Title, Button, createTheme, Input, Menu, Modal, Paper, SegmentedControl, TextInput, Tooltip, type CSSVariablesResolver, type MantineColorsTuple } from "@mantine/core";
import classes from "./theme.module.css";
import tokens from "./tokens.json";
import { tokenVariables } from "./tokenVariables";

const px = (n: number) => `${n}px`;

/** compact is the 40px button that sits beside a card's title. */
function buttonSize(size: unknown, variant: unknown): Record<string, string> {
  if (size === "compact") return { "--button-height": "40px", "--button-padding-x": px(BUTTON_PADDING.compact), "--button-radius": px(tokens.radius.md), "--button-fz": px(tokens.fontSize.md) };
  if (size === "row") return { "--button-height": "40px", "--button-padding-x": px(BUTTON_PADDING.row), "--button-fz": px(tokens.fontSize.md) };
  if (size === "sm") return { "--button-height": px(tokens.controlHeight.sm), "--button-padding-x": px(BUTTON_PADDING.small) };
  return { "--button-height": px(tokens.controlHeight.md), "--button-padding-x": px(variant === "filled" ? BUTTON_PADDING.filled : BUTTON_PADDING.other) };
}
const scale = (values: Record<string, number>) => Object.fromEntries(Object.entries(values).map(([k, v]) => [k, px(v)]));

/** The house buttons are narrower than Mantine's, and the filled one a little wider than the rest. */
const BUTTON_PADDING = { filled: 18, other: 16, small: 18, compact: 12, row: 18 };
/** How long the pointer rests on something before its tooltip shows */
const TOOLTIP_DELAY_MS = 400;

export const theme = createTheme({
  primaryColor: "accent",
  primaryShade: 6,
  colors: {
    accent: tokens.accentShades as unknown as MantineColorsTuple,
    dark: tokens.darkShades.map((name) => tokens.color[name as keyof typeof tokens.color]) as unknown as MantineColorsTuple,
  },
  fontFamily: tokens.font.body,
  fontFamilyMonospace: tokens.font.mono,
  headings: {
    fontFamily: tokens.font.body,
    fontWeight: "700",
    sizes: { h1: { fontSize: px(tokens.fontSize.title), lineHeight: "1.1" }, h2: { fontSize: px(tokens.fontSize.md), fontWeight: "600", lineHeight: String(tokens.lineHeight) } },
  },
  fontSizes: scale(tokens.fontSize),
  lineHeights: { xs: String(tokens.lineHeight), sm: String(tokens.lineHeight), md: String(tokens.lineHeight), lg: String(tokens.lineHeight), xl: String(tokens.lineHeight) },
  radius: scale(tokens.radius),
  defaultRadius: "lg",
  spacing: scale(tokens.space),
  cursorType: "pointer",
  components: {
    Button: Button.extend({
      defaultProps: { size: "md", variant: "default" },
      classNames: { root: classes.button, label: classes.buttonLabel },
      vars: (_theme, props) => ({
        root: {
          ...buttonSize(props.size, props.variant),
          ...(props.variant === "filled" ? { "--button-color": tokens.color["accent-ink"] } : {}),
        },
      }),
    }),
    ActionIcon: ActionIcon.extend({
      defaultProps: { size: "lg", variant: "subtle" },
      classNames: { root: classes.actionIcon },
      vars: () => ({ root: { "--ai-hover": tokens.color.raised, "--ai-color": tokens.color.muted } }),
    }),
    TextInput: TextInput.extend({ defaultProps: { size: "md" } }),
    Input: Input.extend({
      defaultProps: { size: "md" },
      classNames: { input: classes.input },
      vars: (_theme, props) => ({ wrapper: { "--input-height": px(props.size === "sm" ? tokens.controlHeight.sm : tokens.controlHeight.md) } }),
      styles: { input: { background: tokens.color.sunken, borderColor: tokens.color["line-strong"] } },
    }),
    Paper: Paper.extend({
      defaultProps: { radius: "xl", withBorder: true, p: "md" },
      classNames: { root: classes.paper },
    }),
    SegmentedControl: SegmentedControl.extend({
      defaultProps: { radius: "lg", withItemsBorders: false, transitionDuration: 0 },
      classNames: { root: classes.segments, control: classes.segmentControl, input: classes.segmentInput, label: classes.segmentLabel, innerLabel: classes.segmentInner, indicator: classes.segmentIndicator },
    }),
    Menu: Menu.extend({
      defaultProps: { position: "bottom-end", offset: 6 },
      classNames: { dropdown: classes.menu, item: classes.menuItem, divider: classes.menuDivider },
    }),
    Tooltip: Tooltip.extend({
      defaultProps: { position: "bottom-start", offset: 6, openDelay: TOOLTIP_DELAY_MS },
      classNames: { tooltip: classes.tooltip },
    }),
    Modal: Modal.extend({
      classNames: { overlay: classes.modalOverlay, content: classes.modalContent, header: classes.modalHeader, title: classes.modalTitle, body: classes.modalBody, close: classes.modalClose },
    }),
    Select: Select.extend({
      defaultProps: { size: "md" },
      classNames: { dropdown: classes.menu, option: classes.selectOption },
    }),
    RadioIndicator: RadioIndicator.extend({
      defaultProps: { variant: "outline", size: "sm" },
      classNames: { indicator: classes.radio },
    }),
    RadioCard: RadioCard.extend({
      defaultProps: { radius: 0, withBorder: false },
      classNames: { card: classes.radioCard },
    }),
    Title: Title.extend({ classNames: { root: classes.title } }),
    Badge: Badge.extend({
      defaultProps: { radius: "round", variant: "default" },
      classNames: { root: classes.badge, label: classes.badgeLabel },
    }),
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
