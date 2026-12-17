import styles from "./LiveInputs.module.css";

export type ColorInput = { name: string; hex: string };
export type NumberInput = { name: string; text: string; wide: boolean };

/** The values a script sends in, as they change: colours with a swatch, numbers in a row each. */
export function LiveInputs({ colors, numbers }: { colors: ColorInput[]; numbers: NumberInput[] }) {
  return (
    <div className={styles.grid}>
      {colors.map((input) => (
        <div key={input.name} className={styles.row}>
          <span className={styles.swatch} style={{ background: input.hex }} />
          <span className={styles.name}>{input.name}</span>
          <span className={styles.hex}>{input.hex}</span>
        </div>
      ))}
      {numbers.map((input) => (
        <div key={input.name} className={styles.row} data-wide={input.wide || undefined}>
          <span className={styles.name}>{input.name}</span>
          <span className={styles.number}>{input.text}</span>
        </div>
      ))}
    </div>
  );
}
