import { useState } from "react";
import type { OptionView, PanelItem, SecretView, Value } from "../bindings";
import { parseColor } from "../color";
import { ColorField, Input, Range, Segments, Select } from "../ui";
import styles from "./OptionControls.module.css";
import { t } from "../texts";

export type Chosen = { [path: string]: Value };

/** Whether a chosen value differs from what `config.luau` gives by default. */
function changedFromDefault(option: OptionView, chosen: Chosen): boolean {
  return option.path in chosen && chosen[option.path] !== option.kind.default;
}

/** The option's label, with a dot when it's been changed from its default. */
function Label({ option, changed }: { option: OptionView; changed: boolean }) {
  return (
    <span className={styles.label}>
      {option.label}
      {changed && <span role="img" aria-label={t("options.changed")} className={styles.changed} />}
    </span>
  );
}

function Control({ option, changed, segmented, onChange }: { option: OptionView; changed: boolean; segmented: boolean; onChange: (value: Value) => void }) {
  const id = `option-${option.path}`;
  const kind = option.kind;
  switch (kind.type) {
    case "toggle":
      return (
        <label className={styles.row}>
          <Label option={option} changed={changed} />
          <input id={id} type="checkbox" checked={option.value === true} onChange={(e) => onChange(e.target.checked)} />
        </label>
      );
    case "range": {
      const value = typeof option.value === "number" ? option.value : (kind.default ?? 0);
      return (
        <div className={styles.range}>
          <div className={styles.rangeHead}>
            <label htmlFor={id}>
              <Label option={option} changed={changed} />
            </label>
            <span className={styles.rangeValue}>
              {value}
              {kind.unit ? ` ${kind.unit}` : ""}
            </span>
          </div>
          <Range
            id={id}
            className={styles.rangeInput}
            min={kind.min ?? 0}
            max={kind.max ?? 1}
            step={kind.step ?? "any"}
            value={value}
            onChange={(e) => onChange(Number(e.target.value))}
          />
        </div>
      );
    }
    case "number":
      return (
        <label className={styles.row}>
          <span className={styles.label}>
            {option.label}
            {kind.unit ? ` (${kind.unit})` : ""}
            {changed && <span role="img" aria-label={t("options.changed")} className={styles.changed} />}
          </span>
          <Input
            id={id}
            type="number"
            variant="compact"
            className={styles.field}
            min={kind.min ?? undefined}
            max={kind.max ?? undefined}
            step={kind.step ?? "any"}
            value={typeof option.value === "number" ? option.value : ""}
            onChange={(e) => onChange(Number(e.target.value))}
          />
        </label>
      );
    case "text":
      return (
        <label className={`${styles.row} ${styles.textRow}`}>
          <Label option={option} changed={changed} />
          <Input
            id={id}
            type="text"
            variant="compact"
            className={styles.field}
            placeholder={kind.placeholder ?? undefined}
            maxLength={kind.max_length ?? undefined}
            value={typeof option.value === "string" ? option.value : ""}
            onChange={(e) => onChange(e.target.value)}
          />
        </label>
      );
    case "choice":
      if (segmented)
        return (
          <div className={`${styles.row} ${styles.choiceRow}`}>
            <Label option={option} changed={changed} />
            <Segments compact label={option.label} options={kind.values.map((v) => ({ value: v, name: v }))} value={typeof option.value === "string" ? option.value : kind.default} onChange={onChange} />
          </div>
        );
      return (
        <div className={styles.row}>
          <label id={`${id}-label`}>
            <Label option={option} changed={changed} />
          </label>
          <Select
            id={id}
            labelledBy={`${id}-label`}
            className={styles.choice}
            compact
            value={typeof option.value === "string" ? option.value : kind.default}
            onChange={onChange}
            options={kind.values.map((v) => ({ value: v, label: v }))}
          />
        </div>
      );
    case "color": {
      // As everywhere else, a saved value that isn't a colour is left for the default
      const value = (typeof option.value === "string" ? parseColor(option.value) : null) ?? kind.default;
      return (
        <div className={styles.row}>
          <label htmlFor={id}>
            <Label option={option} changed={changed} />
          </label>
          <ColorField id={id} value={value} alpha={kind.alpha} onChange={onChange} />
        </div>
      );
    }
  }
}

/** Not set: type a value. Set: only Replace, and the value never shows. Enter or leaving the field keeps what's typed. */
function SecretField({ secret, onChoose }: { secret: SecretView; onChoose: (value: string) => void }) {
  const id = `option-${secret.path}`;
  const [replacing, setReplacing] = useState(false);
  const [typed, setTyped] = useState("");
  const keep = () => {
    if (typed !== "") onChoose(typed);
    setTyped("");
    setReplacing(false);
  };
  const cancel = () => {
    setTyped("");
    setReplacing(false);
  };
  return (
    <div className={styles.row}>
      <label htmlFor={id} className={styles.label}>
        {secret.label}
      </label>
      {secret.set && !replacing ? (
        <span className={styles.secretSet}>
          {t("options.set")}
          <button type="button" className={styles.replace} aria-label={t("options.replaceSecret", { label: secret.label })} onClick={() => setReplacing(true)}>
            {t("options.replace")}
          </button>
        </span>
      ) : (
        <Input
          id={id}
          type="password"
          variant="compact"
          className={styles.field}
          autoComplete="off"
          autoFocus={replacing}
          placeholder={replacing ? undefined : t("options.notSet")}
          value={typed}
          onChange={(e) => setTyped(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") keep();
            if (e.key === "Escape") cancel();
          }}
          onBlur={keep}
        />
      )}
    </div>
  );
}

/** A section whose options fold away under its heading. */
function FoldingSection({ label, children }: { label: string; children: React.ReactNode }) {
  const [open, setOpen] = useState(true);
  return (
    <div className={styles.section}>
      <button type="button" className={styles.fold} aria-expanded={open} onClick={() => setOpen(!open)}>
        <span aria-hidden="true" className={styles.foldMark} data-open={open || undefined}>
          ▾
        </span>
        {label}
      </button>
      {open && children}
    </div>
  );
}

/** `panel` fills the options panel; `rows` and `stacked` fit a layer's cards, with choices side by side. */
export type OptionsLayout = "panel" | "rows" | "stacked";

/**
 * Chosen values show at once; the panel from `config.luau` catches up after its next run.
 * `marks` dots each option changed from its default; `foldable` lets sections fold.
 */
export function OptionControls({
  items,
  chosen,
  onChange,
  onSecret,
  marks = false,
  foldable = false,
  layout = "panel",
}: {
  items: PanelItem[];
  chosen: Chosen;
  onChange: (path: string, value: Value) => void;
  onSecret: (path: string, value: string) => void;
  marks?: boolean;
  foldable?: boolean;
  layout?: OptionsLayout;
}) {
  return (
    <div className={styles.list} data-layout={layout}>
      {items.map((item) => {
        if (item.item === "heading") {
          return (
            <div key={`heading-${item.text}`} className={styles.heading}>
              {item.text}
            </div>
          );
        }
        if (item.item === "section") {
          const inner = <OptionControls items={item.items} chosen={chosen} onChange={onChange} onSecret={onSecret} marks={marks} foldable={foldable} layout={layout} />;
          if (foldable) {
            return (
              <FoldingSection key={item.path} label={item.label}>
                {inner}
              </FoldingSection>
            );
          }
          return (
            <div key={item.path} className={styles.section}>
              <div className={styles.heading}>{item.label}</div>
              {inner}
            </div>
          );
        }
        if (!item.visible) return null;
        if (item.item === "secret") {
          return (
            <div key={item.path}>
              <SecretField secret={item} onChoose={(value) => onSecret(item.path, value)} />
              {item.hint && <div className={styles.hint}>{item.hint}</div>}
            </div>
          );
        }
        return (
          <div key={item.path}>
            <Control
              option={item.path in chosen ? { ...item, value: chosen[item.path] ?? item.value } : item}
              segmented={layout !== "panel"}
              changed={marks && changedFromDefault(item, chosen)}
              onChange={(value) => onChange(item.path, value)}
            />
            {item.hint && <div className={styles.hint}>{item.hint}</div>}
          </div>
        );
      })}
    </div>
  );
}
