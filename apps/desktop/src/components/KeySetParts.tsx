import { useId, useState, type ReactNode } from "react";
import { ActionIcon, Popover, Text, UnstyledButton } from "@mantine/core";
import type { ResourceFile } from "../bindings";
import { Input } from "./Input";
import { Tag } from "./Tag";
import { ResourcePreview, type Thumb } from "../screens/ResourceGallery";
import styles from "./KeySetParts.module.css";

/** An icon takes half the key, as the keyboard draws a designed key's SVG */
const ICON_SHARE = 0.5;

export const lookName = (path: string) => path.replace(/\.sprite\.json$/, "");
const lookKind = (file: ResourceFile) => (file.sprite ? "Sprite" : (file.path.split(".").pop() ?? "").toUpperCase());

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
  const shown = looks.filter((f) => f.path.toLowerCase().includes(query.trim().toLowerCase()));
  return (
    <Popover opened={open} onChange={setOpen} position="bottom-start" offset={6} unstyled>
      <Popover.Target>
        <UnstyledButton className={styles.lookButton} aria-label={`Change look, now ${chosen ? lookName(chosen) : "none"}`} title="Change look" onClick={() => setOpen((o) => !o)}>
          {children}
          <span aria-hidden="true" className={styles.lookCaret}>
            ▾
          </span>
        </UnstyledButton>
      </Popover.Target>
      <Popover.Dropdown className={styles.lookMenu}>
          <Input type="search" placeholder="Search resources" aria-label="Search resources" value={query} onChange={(e) => setQuery(e.target.value)} />
          <div role="listbox" aria-label="Resources" className={styles.lookList}>
            {shown.map((file) => (
              <UnstyledButton
                key={file.path}
                role="option"
                aria-selected={file.path === chosen}
                className={styles.lookOption}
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
              </UnstyledButton>
            ))}
            {shown.length === 0 && <Text p={8} fz={12} c="dimmed">{looks.length === 0 ? "No pictures in the keyboard's resources" : "No resources match"}</Text>}
          </div>
          <UnstyledButton
            className={styles.addLook}
            onClick={() => {
              setOpen(false);
              onAdd();
            }}
          >
            Add to resources…
          </UnstyledButton>
      </Popover.Dropdown>
    </Popover>
  );
}


/** The dark stage the picked key sits on, pressed by a click. */
export function PressStage({ label, down, onPress, children }: { label: string | null; down: boolean; onPress: () => void; children: ReactNode }) {
  return (
    <div className={styles.stage}>
      {label && (
        <UnstyledButton className={styles.pressable} data-down={down || undefined} aria-label={`Press ${label}`} onClick={onPress}>
          {children}
        </UnstyledButton>
      )}
    </div>
  );
}

/** One key in the set's key list, ringed while it's the picked one. */
export function KeyRow({ on, onPick, face, title }: { on: boolean; onPick: () => void; face: ReactNode; title: string }) {
  return (
    <UnstyledButton className={styles.keyRow} aria-current={on || undefined} onClick={onPick}>
      {face}
      <Text fz={13} flex={1} miw={0} truncate>
        {title}
      </Text>
    </UnstyledButton>
  );
}

export const keySetClass = { source: styles.source };

export function ClearTint({ onClick }: { onClick: () => void }) {
  return (
    <ActionIcon variant="default" radius="md" className={styles.clearTint} aria-label="Remove tint" title="Remove tint" onClick={onClick}>
      ×
    </ActionIcon>
  );
}
