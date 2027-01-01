import { useRef, useState, type ReactNode, type RefObject } from "react";
import { Link } from "react-router";
import { useGridHoverPlay } from "./hoverPlay";
import { Input, Menu, MenuDivider, MenuItem, MenuLink, Tag } from "../ui";
import styles from "./LibraryCard.module.css";
import { t } from "../texts";

export type CardActions = {
  duplicate: (id: string) => void;
  rename: (id: string, title: string) => void;
  export: (id: string) => void;
  reveal: (id: string) => void;
  remove: (id: string) => void;
};

/**
 * What a card does: open its editor, with the ⋯ menu, be picked (the library in select mode), only be
 * copied (a built-in one, which has nothing to edit), with a ⋯ menu of just Duplicate, or nothing yet, as
 * a video that can't be picked until it's converted.
 */
export type CardUse = { kind: "edit"; href: string; actions: CardActions } | { kind: "pick"; onPick: () => void } | { kind: "copy"; onCopy: () => void } | { kind: "unavailable" };

type Props = {
  id: string;
  title: string;
  version: string;
  /** The picture, playing while `live` (hovered or focused for a moment) */
  preview: (live: boolean) => ReactNode;
  tags?: ReactNode;
  /** The tag for one in use, such as "Active", or none */
  inUse: string | null;
  /** Where that tag shows: under the title, or left to `preview` to draw on the picture */
  inUseTag?: "row" | "preview";
  use: CardUse;
};

function DotsIcon() {
  return (
    <svg width="18" height="18" viewBox="0 0 18 18" aria-hidden="true" fill="currentColor">
      <circle cx="4" cy="9" r="1.6" />
      <circle cx="9" cy="9" r="1.6" />
      <circle cx="14" cy="9" r="1.6" />
    </svg>
  );
}

/** A menu clones its trigger, so this is the element itself, not a component around it. */
const moreButton = (title: string) => (
  <button type="button" className={styles.more} aria-label={t("library.moreActionsFor", { title })}>
    <DotsIcon />
  </button>
);

/** A widget or background in the library: its preview, title and tags; opened to edit, or picked. */
export function LibraryCard({ id, title, version, preview, tags, inUse, inUseTag = "row", use }: Props) {
  const { live, start, stop } = useGridHoverPlay();
  const [renaming, setRenaming] = useState(false);
  const renameField = useRef<HTMLInputElement>(null);
  const body = (name: ReactNode) => (
    <>
      {preview(live === id)}
      <div className={styles.body}>
        <div className={styles.nameRow}>
          {name}
          <span className={styles.small}>{version}</span>
        </div>
        {(tags || (inUse && inUseTag === "row")) && (
          <div className={styles.tags}>
            {tags}
            {inUse && inUseTag === "row" && <Tag tone="active">{inUse}</Tag>}
          </div>
        )}
      </div>
    </>
  );
  const name = <span className={styles.name}>{title}</span>;

  return (
    <div className={styles.slot} onPointerEnter={() => start(id)} onPointerLeave={() => stop(id)} onFocus={() => start(id)} onBlur={() => stop(id)}>
      {use.kind === "copy" ? (
        <div className={styles.card}>{body(name)}</div>
      ) : use.kind === "unavailable" ? (
        <div className={styles.card} aria-disabled="true" data-unavailable>
          {body(name)}
        </div>
      ) : use.kind === "pick" ? (
        <button type="button" className={styles.card} onClick={use.onPick}>
          {body(name)}
        </button>
      ) : renaming ? (
        <div className={styles.card}>{body(<RenameField field={renameField} id={id} title={title} actions={use.actions} onDone={() => setRenaming(false)} />)}</div>
      ) : (
        <Link className={styles.card} to={use.href}>
          {body(name)}
        </Link>
      )}
      {use.kind === "edit" && <CardMenu id={id} title={title} href={use.href} actions={use.actions} inUse={inUse !== null} onRename={() => setRenaming(true)} onRenameShown={() => renameField.current?.select()} />}
      {use.kind === "copy" && (
        <Menu
          trigger={moreButton(title)}
        >
          <MenuItem onSelect={use.onCopy}>{t("common.duplicate")}</MenuItem>
        </Menu>
      )}
    </div>
  );
}

function RenameField({ field, id, title, actions, onDone }: { field: RefObject<HTMLInputElement | null>; id: string; title: string; actions: CardActions; onDone: () => void }) {
  const [draft, setDraft] = useState(title);
  const finish = () => {
    onDone();
    if (draft.trim() && draft !== title) actions.rename(id, draft);
  };
  return (
    <Input
      ref={field}
      variant="inline"
      aria-label={t("common.title")}
      value={draft}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={finish}
      onKeyDown={(e) => {
        if (e.key === "Enter") finish();
        if (e.key === "Escape") onDone();
      }}
    />
  );
}

type CardMenuProps = { id: string; title: string; href: string; actions: CardActions; inUse: boolean; onRename: () => void; onRenameShown: () => void };

/** The ⋯ menu. After Rename it hands focus to the title field once it has closed, rather than back to ⋯. */
function CardMenu({ id, title, href, actions, inUse, onRename, onRenameShown }: CardMenuProps) {
  const renaming = useRef(false);
  return (
    <Menu
      onClosed={() => {
        if (!renaming.current) return;
        renaming.current = false;
        onRenameShown();
      }}
      trigger={moreButton(title)}
    >
      <MenuLink to={href}>{t("common.edit")}</MenuLink>
      <MenuItem onSelect={() => actions.duplicate(id)}>{t("common.duplicate")}</MenuItem>
      <MenuItem
        onSelect={() => {
          renaming.current = true;
          onRename();
        }}
      >
        {t("common.rename")}
      </MenuItem>
      <MenuItem onSelect={() => actions.export(id)}>{t("library.exportDeck")}</MenuItem>
      <MenuItem onSelect={() => actions.reveal(id)}>{t("common.showInFolder")}</MenuItem>
      <MenuDivider />
      {inUse ? (
        <MenuItem disabled>{t("library.deleteActive")}</MenuItem>
      ) : (
        <MenuItem danger onSelect={() => actions.remove(id)}>
          {t("common.delete")}
        </MenuItem>
      )}
    </Menu>
  );
}
