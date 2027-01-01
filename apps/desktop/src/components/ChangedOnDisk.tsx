import type { AskedAboutDisk } from "../savingOver";
import { Button, ButtonRow, Dialog, Text } from "../ui";
import { t } from "../texts";

/** Asks what a save should do when `title` isn't on disk as the editor opened it. */
export function ChangedOnDisk({ title, asked }: { title: string; asked: AskedAboutDisk | null }) {
  if (!asked) return null;
  const { change, choose } = asked;
  return (
    <Dialog title={change === "changed" ? t("savingOver.titleChanged", { title }) : t("savingOver.titleDeleted", { title })} width={480} onClose={() => choose("cancel")}>
      <Text>{change === "changed" ? t("common.changedOnDisk") : t("common.deletedOnDisk")}</Text>
      <ButtonRow>
        <Button onClick={() => choose("cancel")}>{t("common.cancel")}</Button>
        {change === "changed" && <Button onClick={() => choose("use disk")}>{t("savingOver.useTheVersionOnDisk")}</Button>}
        <Button variant="primary" onClick={() => choose("save mine")}>
          {t("savingOver.saveMine")}
        </Button>
      </ButtonRow>
    </Dialog>
  );
}
