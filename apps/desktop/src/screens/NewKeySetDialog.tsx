import { commands } from "../bindings";
import { Dialog } from "../ui";

import { useNewItem, NewItemTitle, NewItemEnd } from "../components/NewItem";
import { t } from "../texts";

const KEY_SET = { kind: "key_set", unnamed: "keys", route: "/key-sets" };

export function NewKeySetDialog({ onClose }: { onClose: () => void }) {
  const item = useNewItem(KEY_SET);
  const create = () => item.create((title, id) => commands.createKeySet({ title, id }));

  return (
    <Dialog title={t("keySets.newKeySet")} width={420} onClose={onClose}>
      <NewItemTitle item={item} inputId="nk-title" />

      <NewItemEnd item={item} onCreate={() => void create()} onClose={onClose} />
    </Dialog>
  );
}
