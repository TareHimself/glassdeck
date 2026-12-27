import type { AskedAboutDisk } from "../savingOver";
import { Button, ButtonRow, Dialog, Text } from "../ui";

/** Asks what a save should do when `title` isn't on disk as the editor opened it. */
export function ChangedOnDisk({ title, asked }: { title: string; asked: AskedAboutDisk | null }) {
  if (!asked) return null;
  const { change, choose } = asked;
  return (
    <Dialog title={change === "changed" ? `${title} changed on disk` : `${title} was deleted`} width={480} onClose={() => choose("cancel")}>
      <Text>{change === "changed" ? "It changed after you opened it here." : "It was deleted after you opened it here."}</Text>
      <ButtonRow>
        <Button onClick={() => choose("cancel")}>Cancel</Button>
        {change === "changed" && <Button onClick={() => choose("use disk")}>Use the version on disk</Button>}
        <Button variant="primary" onClick={() => choose("save mine")}>
          Save mine
        </Button>
      </ButtonRow>
    </Dialog>
  );
}
