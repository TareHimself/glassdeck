import type { Face } from "../keyLayers";
import styles from "./KeyFace.module.css";

/** A key's face filling its box: an icon, the key's own drawing, or its title until that's drawn. */
export function KeyFace({ face, title, icon = "60%" }: { face: Face | null; title: string; icon?: string }) {
  if (face?.kind === "drawn") return <img className={styles.drawn} src={face.src} alt="" title={title} />;
  if (face?.kind === "icon")
    return (
      <svg viewBox="0 0 24 24" style={{ width: icon, height: icon }} fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <path d={face.d} />
      </svg>
    );
  return <span className={styles.title}>{title}</span>;
}
