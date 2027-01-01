import { useState, type ComponentProps, type ReactNode } from "react";
import { useNavigate } from "react-router";
import type { LibraryError } from "../bindings";
import { slug, type Answer } from "../library";
import { describeLibraryError } from "../libraryErrors";
import { Button, ButtonRow, classes, Field, Input, Stack, Text } from "../ui";
import { Problem } from "./Problem";
import styles from "./NewItem.module.css";
import { t } from "../texts";

/** A New dialog's preview on the left and its fields on the right, stacking when narrow. */
export function NewItemColumns({ preview, children }: { preview: ReactNode; children: ReactNode }) {
  return (
    <div className={styles.columns}>
      <div className={styles.preview}>{preview}</div>
      <Stack gap="lg" className={styles.form}>
        {children}
      </Stack>
    </div>
  );
}

const ID_PREFIX = "local.user";

/** What a New dialog is making: `kind` starts its id, `unnamed` stands in for an empty title, `route` is where its editor opens. */
export type NewItemKind = { kind: string; unnamed: string; route: string };

export type NewItem = {
  kind: NewItemKind;
  title: string;
  id: string;
  problem: LibraryError | null;
  creating: boolean;
  setTitle: (title: string) => void;
  /** A title for one that has none yet, such as its file's name. */
  suggestTitle: (title: string) => void;
  setProblem: (problem: LibraryError | null) => void;
  /** Makes it with `make`, then opens its editor. */
  create: (make: (title: string, id: string) => Promise<Answer<{ id: string }>>) => Promise<void>;
};

/** A New dialog's title, the id it gives, and creating it. */
export function useNewItem(kind: NewItemKind): NewItem {
  const navigate = useNavigate();
  const [title, setTitle] = useState("");
  const [problem, setProblem] = useState<LibraryError | null>(null);
  const [creating, setCreating] = useState(false);
  const id = `${ID_PREFIX}.${slug(title) || kind.unnamed}`;
  return {
    kind,
    title,
    id,
    problem,
    creating,
    setTitle: (next) => {
      setTitle(next);
      setProblem(null);
    },
    suggestTitle: (suggested) => setTitle((current) => current || suggested),
    setProblem,
    create: async (make) => {
      setCreating(true);
      const result = await make(title, id);
      setCreating(false);
      if (result.status === "ok") void navigate(`${kind.route}/${result.data.id}`);
      else setProblem(result.error);
    },
  };
}

export function NewItemTitle({ item, inputId }: { item: NewItem; inputId: string }) {
  return (
    <Field label={t("common.title")} htmlFor={inputId}>
      <Input id={inputId} type="text" value={item.title} autoFocus onChange={(e) => item.setTitle(e.target.value)} />
      <ItemId>
        {item.kind.kind}.{item.id}
      </ItemId>
    </Field>
  );
}

/** A New dialog's last rows: why creating failed, anything else to say, then Cancel and Create. */
export function NewItemEnd({ item, create = t("library.create"), ready = true, onCreate, onClose, children }: { item: NewItem; create?: string; ready?: boolean; onCreate: () => void; onClose: () => void; children?: ReactNode }) {
  return (
    <>
      {item.problem && <Problem>{describeLibraryError(item.problem)}</Problem>}
      {children}
      <ButtonRow>
        <Button variant="quiet" onClick={onClose}>
          {t("common.cancel")}
        </Button>
        <Button variant="primary" disabled={item.creating || !ready} onClick={onCreate}>
          {create}
        </Button>
      </ButtonRow>
    </>
  );
}

/** The id a new item gets from its title. */
function ItemId({ children }: { children: ReactNode }) {
  return (
    <Text mono size="xs" tone="muted" className={styles.id}>
      {children}
    </Text>
  );
}

/** The framed 16:9 area a new background or effect is previewed in. */
export function PreviewStage({ className, wallpaper, ...rest }: ComponentProps<"div"> & { wallpaper?: boolean }) {
  return <div className={classes(styles.stage, wallpaper && styles.wallpaper, className)} {...rest} />;
}

export const newItemClass = { fill: styles.fill, strip: styles.strip, sizes: styles.sizes, bound: styles.bound, box: styles.box };
