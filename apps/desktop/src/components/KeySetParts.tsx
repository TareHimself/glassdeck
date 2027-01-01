import { useId, useState, type ReactNode } from "react";
import type { ResourceFile } from "../bindings";
import { IconButton, Input, PlainButton, Popover, Tag, Text } from "../ui";
import { ResourcePreview, type Thumb } from "./ResourceGallery";
import styles from "./KeySetParts.module.css";
import { matchesQuery } from "../search";
import { t } from "../texts";

/** An icon takes half the key, as the keyboard draws a designed key's SVG */
const ICON_SHARE = 0.5;

export const lookName = (path: string) => path.replace(/\.sprite\.json$/, "");
const lookKind = (file: ResourceFile) => (file.sprite ? t("keySetEditor.sprite") : (file.path.split(".").pop() ?? "").toUpperCase());

/** Multiplies each pixel's colour by `tint` (`#rrggbbaa`), as the keyboard does. */
function Tinted({ tint, size, children }: { tint: string | null; size: number; children: ReactNode }) {
  const id = `tint-${useId().replace(/[^a-z0-9]/gi, "")}`;
  if (!tint) return children;
  const [r, g, b, a] = [1, 3, 5, 7].map((at) => parseInt(tint.slice(at, at + 2), 16) / 255);
  return (
    <>
      <svg className={styles.filters} aria-hidden="true">
        <filter id={id} colorInterpolationFilters="sRGB">
          <feColorMatrix type="matrix" values={`${r} 0 0 0 0  0 ${g} 0 0 0  0 0 ${b} 0 0  0 0 0 ${a} 0`} />
        </filter>
      </svg>
      <span className={styles.tinted} style={{ width: size, height: size, filter: `url(#${id})` }}>
        {children}
      </span>
    </>
  );
}

/** A key's face at `size` pixels: a designed key's look, or a scripted key as the saved set draws it. */
export function KeySetKeyFace({ setId, look, tint, thumb, drawn, title, size }: { setId: string; look?: ResourceFile; tint?: string | null; thumb?: Thumb; drawn?: string; title: string; size: number }) {
  const icon = look?.path.toLowerCase().endsWith(".svg");
  const inner = icon ? Math.round(size * ICON_SHARE) : size;
  return (
    <span className={styles.face} style={{ width: size, height: size }} title={title}>
      {look ? (
        <Tinted tint={tint ?? null} size={inner}>
          <ResourcePreview id={setId} file={look} thumb={thumb} size={inner} />
        </Tinted>
      ) : drawn ? (
        <img src={drawn} alt="" className={styles.drawn} />
      ) : (
        <span className={styles.initial}>{title.slice(0, 1)}</span>
      )}
    </span>
  );
}

export function LookPicker({ setId, looks, thumbs, chosen, onPick, onAdd, children }: { setId: string; looks: ResourceFile[]; thumbs: Map<string, Thumb>; chosen: string; onPick: (path: string) => void; onAdd: () => void; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const shown = looks.filter((f) => matchesQuery(query, f.path));
  return (
    <Popover
      label={t("keySetEditor.looks")}
      open={open}
      onOpenChange={setOpen}
      className={styles.lookMenu}
      trigger={
        <PlainButton className={styles.lookButton} aria-label={t("keySetEditor.changeLookNow", { look: chosen ? lookName(chosen) : t("keySetEditor.noLookNow") })} title={t("keySetEditor.changeLook")}>
          {children}
          <span aria-hidden="true" className={styles.lookCaret}>
            ▾
          </span>
        </PlainButton>
      }
    >
        <Input type="search" placeholder={t("keySetEditor.searchResources")} aria-label={t("keySetEditor.searchResources")} value={query} onChange={(e) => setQuery(e.target.value)} />
        <div role="listbox" aria-label={t("common.resources")} className={styles.lookList}>
          {shown.map((file) => (
            <PlainButton
              className={styles.lookOption}
              key={file.path}
              role="option"
              aria-selected={file.path === chosen}
              onClick={() => {
                onPick(file.path);
                setOpen(false);
                setQuery("");
              }}
            >
              <span className={styles.lookThumb}>
                <ResourcePreview id={setId} file={file} thumb={thumbs.get(`${file.half}:${file.path}`)} size={18} />
              </span>
              <span className={styles.lookPath}>{lookName(file.path)}</span>
              <Tag>{lookKind(file)}</Tag>
            </PlainButton>
          ))}
          {shown.length === 0 && <Text size="xs" tone="muted" className="p-sm">{looks.length === 0 ? t("keySetEditor.noPictures") : t("keySetEditor.noResourcesMatch")}</Text>}
        </div>
        <PlainButton
          className={styles.addLook}
          onClick={() => {
            setOpen(false);
            onAdd();
          }}
        >
          {t("keySetEditor.addToResources")}
        </PlainButton>
    </Popover>
  );
}


/** The dark stage the picked key sits on, pressed by a click. */
export function PressStage({ label, down, onPress, children }: { label: string | null; down: boolean; onPress: () => void; children: ReactNode }) {
  return (
    <div className={styles.stage}>
      {label && (
        <PlainButton className={styles.pressable} data-down={down || undefined} aria-label={t("keySetEditor.press", { label })} onClick={onPress}>
          {children}
        </PlainButton>
      )}
    </div>
  );
}

/** One key in the set's key list, ringed while it's the picked one. */
export function KeyRow({ on, onPick, face, title }: { on: boolean; onPick: () => void; face: ReactNode; title: string }) {
  return (
    <PlainButton className={styles.keyRow} aria-current={on || undefined} onClick={onPick}>
      {face}
      <Text size="sm" truncate className="flex-1 min-w-0">
        {title}
      </Text>
    </PlainButton>
  );
}

export const keySetClass = { source: styles.source, resources: styles.resources };

export function ClearTint({ onClick }: { onClick: () => void }) {
  return (
    <IconButton look="boxed" size="xxs" className="text-muted" aria-label={t("keySetEditor.removeTint")} title={t("keySetEditor.removeTint")} onClick={onClick}>
      ×
    </IconButton>
  );
}
