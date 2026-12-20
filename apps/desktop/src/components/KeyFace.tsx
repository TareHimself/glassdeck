import type { Face } from "../keyLayers";
import styles from "./KeyFace.module.css";

/** A key's face filling its box: the key's own drawing, or its title until that's drawn. */
export function KeyFace({ face, title }: { face: Face | null; title: string }) {
  if (face) return <img className={styles.drawn} src={face.src} alt="" title={title} />;
  return <span className={styles.title}>{title}</span>;
}
