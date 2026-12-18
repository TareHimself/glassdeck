import type { ReactElement } from "react";
import { FileTrigger, Pressable } from "react-aria-components";
import { asTrigger } from "./trigger";

/** Opens the system file picker from `children`, a button, and hands over the first file picked. */
export function FilePicker({ accept, onPick, children }: { accept: string; onPick: (file: File) => void; children: ReactElement }) {
  return (
    <FileTrigger acceptedFileTypes={accept.split(",")} onSelect={(files) => files?.[0] && onPick(files[0])}>
      <Pressable>{asTrigger(children)}</Pressable>
    </FileTrigger>
  );
}
