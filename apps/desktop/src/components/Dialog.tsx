import type { ReactNode } from "react";
import { Group, Modal } from "@mantine/core";

type Props = {
  title: string;
  width: number;
  /** Without it, only the dialog's own buttons can close it. */
  onClose?: () => void;
  /** Controls beside the title, such as a type switch */
  header?: ReactNode;
  children: ReactNode;
};

const stayOpen = () => {};

/** A dialog over the page, open while it's rendered. With `onClose`, Escape, the close button or a click outside it dismisses it. */
export function Dialog({ title, width, onClose, header, children }: Props) {
  const closable = onClose !== undefined;
  return (
    <Modal.Root opened centered onClose={onClose ?? stayOpen} size={width} closeOnEscape={closable} closeOnClickOutside={closable} transitionProps={{ duration: 0 }}>
      <Modal.Overlay />
      <Modal.Content p={0}>
        <Modal.Header>
          <Modal.Title>{title}</Modal.Title>
          {header}
          {closable && <Modal.CloseButton aria-label="Close" />}
        </Modal.Header>
        <Modal.Body>{children}</Modal.Body>
      </Modal.Content>
    </Modal.Root>
  );
}

/** Cancel and the dialog's main action, at its bottom right. */
export function DialogActions({ children }: { children: ReactNode }) {
  return (
    <Group gap="sm" justify="flex-end">
      {children}
    </Group>
  );
}
