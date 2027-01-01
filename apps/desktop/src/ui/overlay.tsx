import { cloneElement, useEffect, useRef, useState, type HTMLAttributes, type PointerEvent, type ReactElement, type ReactNode } from "react";
import {
  Dialog as AriaDialog,
  DialogTrigger,
  Focusable,
  Heading,
  Menu as AriaMenu,
  MenuItem as AriaMenuItem,
  MenuTrigger,
  Modal,
  ModalOverlay,
  Popover as AriaPopover,
  Pressable,
  Separator,
  Tooltip as AriaTooltip,
  TooltipTrigger,
} from "react-aria-components";
import type { LinkProps } from "react-router";
import { useHref } from "react-router";
import { CloseIcon, IconButton } from "./button";
import { classes } from "./classes";
import { asTrigger } from "./trigger";
import { t } from "../texts";

/** How long the pointer rests on something before its tooltip shows */
const TOOLTIP_DELAY_MS = 400;
/** The gap between a trigger and what it opens */
export const OVERLAY_OFFSET = 6;

export const popoverClass = "min-w-[190px] rounded-lg border border-line-strong bg-popover p-sm shadow-popover outline-none";
const ITEM = "flex min-h-control-row cursor-pointer items-center gap-sm rounded-sm px-md text-md no-underline outline-none data-focused:bg-selected data-disabled:cursor-default data-disabled:text-disabled";

/** A dropdown opened by `trigger`; arrow keys, Escape and clicking outside work as expected. */
export function Menu({
  trigger,
  label,
  className,
  onClosed,
  children,
}: {
  trigger: ReactElement;
  label?: string;
  className?: string;
  /** After it has closed and focus has gone back to the trigger, such as to move focus elsewhere */
  onClosed?: () => void;
  children: ReactNode;
}) {
  return (
    <MenuTrigger onOpenChange={(open) => !open && onClosed && requestAnimationFrame(onClosed)}>
      <Pressable>{asTrigger(trigger)}</Pressable>
      <AriaPopover placement="bottom end" offset={OVERLAY_OFFSET} className={classes(popoverClass, className)}>
        <AriaMenu aria-label={label} className="flex flex-col outline-none">
          {children}
        </AriaMenu>
      </AriaPopover>
    </MenuTrigger>
  );
}

export function MenuItem({ danger, disabled, onSelect, children }: { danger?: boolean; disabled?: boolean; onSelect?: () => void; children: ReactNode }) {
  return (
    <AriaMenuItem isDisabled={disabled} onAction={onSelect} className={classes(ITEM, danger ? "text-danger" : "text-ink")}>
      {children}
    </AriaMenuItem>
  );
}

/** A menu entry that goes to another page in the app. */
export function MenuLink({ to, state, children }: Pick<LinkProps, "to" | "state"> & { children: ReactNode }) {
  return (
    <AriaMenuItem href={useHref(to)} routerOptions={{ state: state as unknown }} className={classes(ITEM, "text-ink")}>
      {children}
    </AriaMenuItem>
  );
}

export function MenuDivider() {
  return <Separator className="mx-sm my-xs border-0 border-t border-line-strong" />;
}

/**
 * Shows `label` under `children` on hover or keyboard focus, lined up with their `align` edge.
 * React Aria only counts a hover once the mouse has moved on the page, and the browser reports the
 * pointer entering before the move that caused it, so the mouse is followed here too.
 */
export function Tooltip({ label, align = "start", side = "bottom", children }: { label: string; align?: "start" | "end"; side?: "top" | "bottom"; children: ReactElement<HTMLAttributes<HTMLElement>> }) {
  const [open, setOpen] = useState(false);
  const timer = useRef<number | undefined>(undefined);
  const cancel = () => window.clearTimeout(timer.current);
  useEffect(() => cancel, []);
  const trigger = cloneElement(children, {
    onPointerEnter: (e: PointerEvent<HTMLElement>) => {
      children.props.onPointerEnter?.(e);
      if (e.pointerType !== "mouse") return;
      cancel();
      timer.current = window.setTimeout(() => setOpen(true), TOOLTIP_DELAY_MS);
    },
    onPointerLeave: (e: PointerEvent<HTMLElement>) => {
      children.props.onPointerLeave?.(e);
      cancel();
      setOpen(false);
    },
  });
  return (
    <TooltipTrigger
      isOpen={open}
      onOpenChange={(next) => {
        cancel();
        setOpen(next);
      }}
      delay={TOOLTIP_DELAY_MS}
      closeDelay={0}
    >
      <Focusable>{asTrigger(trigger)}</Focusable>
      <AriaTooltip
        placement={`${side} ${align}`}
        offset={OVERLAY_OFFSET}
        className="rounded-md border border-line-strong bg-selected px-md py-sm text-xs whitespace-nowrap text-ink shadow-tooltip"
      >
        {label}
      </AriaTooltip>
    </TooltipTrigger>
  );
}

/** Opens `children` under `trigger`, such as a picker; Escape or a click outside closes it. */
export function Popover({
  trigger,
  label,
  open,
  onOpenChange,
  className,
  children,
}: {
  trigger: ReactElement;
  label: string;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  className?: string;
  children: ReactNode;
}) {
  return (
    <DialogTrigger isOpen={open} onOpenChange={onOpenChange}>
      <Pressable>{asTrigger(trigger)}</Pressable>
      <AriaPopover placement="bottom start" offset={OVERLAY_OFFSET} className={classes(popoverClass, className)}>
        <AriaDialog aria-label={label} className="flex flex-col gap-xs outline-none">
          {children}
        </AriaDialog>
      </AriaPopover>
    </DialogTrigger>
  );
}

const stayOpen = () => {};

/** React Aria hides a dialog until an on-screen keyboard opens, 600ms on a touch PC that has none. */
const SHOWN_AT_ONCE = "opacity-100! [clip:auto]! [clip-path:none]! [mask-image:none]!";

/** A dialog over the page, open while it's rendered. With `onClose`, Escape, the close button or a click outside it dismisses it. */
export function Dialog({
  title,
  width,
  onClose,
  header,
  children,
}: {
  title: string;
  width: number;
  /** Without it, only the dialog's own buttons can close it. */
  onClose?: () => void;
  /** Controls beside the title, such as a type switch */
  header?: ReactNode;
  children: ReactNode;
}) {
  const closable = onClose !== undefined;
  return (
    <ModalOverlay
      isOpen
      isDismissable={closable}
      isKeyboardDismissDisabled={!closable}
      onOpenChange={(open) => !open && (onClose ?? stayOpen)()}
      className={classes("fixed inset-0 z-50 flex items-center justify-center overflow-y-auto bg-overlay p-xl", SHOWN_AT_ONCE)}
    >
      <Modal style={{ width }} className={classes("max-w-full rounded-xxl border border-line-strong bg-surface shadow-dialog outline-none", SHOWN_AT_ONCE)}>
        <AriaDialog className="flex flex-col outline-none">
          <div className="flex flex-wrap items-center gap-md px-xl pt-xl">
            <Heading slot="title" className="m-0 flex-auto text-xl font-bold">
              {title}
            </Heading>
            {header}
            {closable && (
              <IconButton aria-label={t("common.close")} size="row" onClick={onClose}>
                <CloseIcon />
              </IconButton>
            )}
          </div>
          <div className="flex flex-col gap-lg px-xl pt-lg pb-xl">{children}</div>
        </AriaDialog>
      </Modal>
    </ModalOverlay>
  );
}
