import { useState, type ReactNode } from "react";
import { NavLink, Outlet, useMatch } from "react-router";
import { describeError, keyboardLabel, useGlassdeckd, type BuildLook, type Connection } from "./glassdeckd";
import { buildLook, installedOf, useKeyboard } from "./keyboard";
import { useUpdating } from "./keyboardUpdate";
import styles from "./Layout.module.css";
import { t } from "./texts";

/** The line under the link state: the keyboard's address, hidden until asked for, or a reason. */
type Detail = { kind: "address"; address: string } | { kind: "text"; text: string };

function linkSummary(connection: Connection, look: BuildLook): { on: boolean; label: string; detail: Detail; warn?: boolean } {
  switch (connection.state) {
    case "connecting":
    case "syncing":
      return { on: false, label: t("sidebar.connecting"), detail: { kind: "text", text: "glassdeckd" } };
    case "starting":
      return { on: false, label: t("sidebar.connecting"), detail: { kind: "text", text: t("sidebar.startingGlassdeckd") } };
    case "lost":
      return { on: false, label: t("sidebar.noGlassdeckd"), detail: { kind: "text", text: describeError(connection.error) } };
    case "connected": {
      const { link } = connection.status;
      return { on: link.connection.state === "connected", warn: link.connection.state === "incompatible", label: keyboardLabel(link.connection, look), detail: { kind: "address", address: link.keyboard } };
    }
  }
}

const HIDDEN_ADDRESS = "•••••••••••••";

function EyeIcon({ crossed }: { crossed: boolean }) {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.6">
      <path d="M1.5 8s2.4-4.5 6.5-4.5S14.5 8 14.5 8s-2.4 4.5-6.5 4.5S1.5 8 1.5 8z" />
      <circle cx="8" cy="8" r="2" />
      {crossed && <path d="M2.5 2.5l11 11" />}
    </svg>
  );
}

function Address({ address }: { address: string }) {
  const [shown, setShown] = useState(false);
  return (
    <div className={styles.addressRow}>
      <span className={styles.detail}>{shown ? address : HIDDEN_ADDRESS}</span>
      <button type="button" className={styles.eye} aria-label={shown ? t("sidebar.hideAddress") : t("sidebar.showAddress")} aria-pressed={shown} onClick={() => setShown(!shown)}>
        <EyeIcon crossed={shown} />
      </button>
    </div>
  );
}

function NavIcon({ children, round = false }: { children: ReactNode; round?: boolean }) {
  return (
    <svg width="18" height="18" viewBox="0 0 18 18" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinejoin={round ? "round" : undefined}>
      {children}
    </svg>
  );
}

const OVERVIEW_ICON = (
  <NavIcon>
    <rect x="2" y="3" width="14" height="10" rx="2" />
    <path d="M6 16h6" />
  </NavIcon>
);
const WIDGETS_ICON = (
  <NavIcon>
    <rect x="2" y="2" width="6" height="6" rx="1.5" />
    <rect x="10" y="2" width="6" height="6" rx="1.5" />
    <rect x="2" y="10" width="14" height="6" rx="1.5" />
  </NavIcon>
);
const BACKGROUNDS_ICON = (
  <NavIcon>
    <circle cx="9" cy="9" r="7" />
    <path d="M3 11c3-3 6 2 12-2" />
  </NavIcon>
);
const EFFECTS_ICON = (
  <NavIcon round>
    <path d="M9 2.5l1.5 5 5 1.5-5 1.5-1.5 5-1.5-5-5-1.5 5-1.5z" />
  </NavIcon>
);
const KEYBOARD_ICON = (
  <NavIcon>
    <rect x="1.5" y="4" width="15" height="10" rx="2" />
    <path d="M4.5 7h1M8.5 7h1M12.5 7h1M5 11h8" />
  </NavIcon>
);
const SETTINGS_ICON = (
  <NavIcon>
    <path d="M2 5.5h6.5M13 5.5h3M2 12.5h3M9.5 12.5H16" />
    <circle cx="10.7" cy="5.5" r="2.2" />
    <circle cx="7.2" cy="12.5" r="2.2" />
  </NavIcon>
);

const LAYERS_ICON = (
  <NavIcon>
    <path d="M9 2l7 3.5-7 3.5-7-3.5z" />
    <path d="M2 9l7 3.5 7-3.5" />
    <path d="M2 12.5l7 3.5 7-3.5" />
  </NavIcon>
);

const KEY_SETS_ICON = (
  <NavIcon>
    <rect x="2" y="2" width="6" height="6" rx="1.5" />
    <rect x="10" y="2" width="6" height="6" rx="1.5" />
    <rect x="2" y="10" width="6" height="6" rx="1.5" />
    <rect x="10" y="10" width="6" height="6" rx="1.5" />
  </NavIcon>
);

export function Layout() {
  const onKeyLayersTab = useMatch("/key-layers") !== null;
  const connection = useGlassdeckd((s) => s.connection);
  const look = useKeyboard(buildLook);
  const link = linkSummary(connection, look);
  const needsSetup = useKeyboard((s) => s.keyboard?.software === "flux");
  const updating = useUpdating();
  const canUpdate = useKeyboard((s) => installedOf(s.keyboard)?.offer.state === "update") && !updating;
  return (
    <div className={styles.shell}>
      <nav aria-label={t("sidebar.main")} className={styles.sidebar}>
        <NavLink className={({ isActive }) => (isActive || onKeyLayersTab ? `${styles.item} active` : styles.item)} to="/" end>
          {OVERVIEW_ICON}
          {t("common.overview")}
        </NavLink>
        <NavLink className={styles.item} to="/widgets">
          {WIDGETS_ICON}
          {t("common.widgets")}
        </NavLink>
        <NavLink className={styles.item} to="/effects">
          {EFFECTS_ICON}
          {t("common.effects")}
        </NavLink>
        <NavLink className={styles.item} to="/backgrounds">
          {BACKGROUNDS_ICON}
          {t("common.backgrounds")}
        </NavLink>
        <NavLink className={styles.item} to="/layers">
          {LAYERS_ICON}
          {t("common.layers")}
        </NavLink>
        <NavLink className={styles.item} to="/key-sets">
          {KEY_SETS_ICON}
          {t("common.keySets")}
        </NavLink>
        <NavLink className={styles.item} to="/keyboard">
          {KEYBOARD_ICON}
          <span className={styles.itemName}>{t("common.keyboard")}</span>
          {(needsSetup || canUpdate) && (
            <span role="img" aria-label={needsSetup ? t("sidebar.needsSetup") : t("sidebar.updateAvailable")} className={styles.badge}>
              !
            </span>
          )}
        </NavLink>
        <NavLink className={styles.item} to="/settings">
          {SETTINGS_ICON}
          {t("common.settings")}
        </NavLink>
        <div className={styles.spacer} />
        <div className={styles.link}>
          <div className={styles.linkState}>
            <span className={styles.dot} data-on={(!needsSetup && link.on) || undefined} data-warn={needsSetup || link.warn || undefined} />
            {needsSetup ? t("sidebar.keyboardNeedsSetup") : link.label}
          </div>
          {link.detail.kind === "address" ? <Address address={link.detail.address} /> : <div className={styles.detail}>{link.detail.text}</div>}
        </div>
      </nav>
      <main className={styles.main}>
        <Outlet />
      </main>
    </div>
  );
}

/** A screen of its own, without the sidebar: editors and the libraries in select mode, which end in going back or a pick. */
export function BareLayout() {
  return (
    <main className={styles.bare}>
      <Outlet />
    </main>
  );
}
