import { chromium } from "@playwright/test";

const [boards, app] = process.argv.slice(2);
if (!boards || !app) throw new Error("usage: node scripts/compare-boards.mjs <boards URL> <mock app URL>");

const TEXT_LOOK = ["fontSize", "fontWeight", "color", "backgroundColor", "borderRadius"];
const BOX_LOOK = ["backgroundColor", "borderRadius", "fontSize", "fontWeight"];
const ICON_LOOK = ["color", "backgroundColor", "borderRadius"];

/** The board draws the search as a styled label around a bare input; Mantine styles the input inside a bare wrapper. */
const SEARCH = { board: "[data-search-box]", app: "[data-search-box] input", look: ["backgroundColor", "borderRadius"], box: { both: "[data-search-box]" } };
/** Where a search's typed text starts, so its text never sits under the magnifier */
const SEARCH_TEXT = { both: "[data-search-box] input", look: ["textStart"], box: { both: "[data-search-box] svg" } };

const PAGES = [
  {
    board: "LayersLibrary.dc.html",
    app: "/layers",
    elements: {
      title: "h1",
      search: SEARCH,
      searchText: SEARCH_TEXT,
      newLayer: ':is(a, button):has-text("New layer")',
      card: "article",
      edit: '[aria-label^="Edit "]',
      delete: { both: '[aria-label^="Delete "]', look: ICON_LOOK },
    },
  },
  {
    board: "SettingsPage.dc.html",
    app: "/settings",
    elements: { title: "h1", label: "h2", group: "[role=radiogroup]" },
  },
  ...[
    ["Widgets.dc.html", "/widgets", "Filter widgets", "New widget", true],
    ["EffectsLibrary.dc.html", "/effects", "Filter effects", "New effect", true],
    ["Backgrounds.dc.html", "/backgrounds", "Filter by type", "New background", false],
  ].map(([board, route, filter, create, imports]) => ({
    board,
    app: route,
    elements: {
      title: "h1",
      search: SEARCH,
      searchText: SEARCH_TEXT,
      filter: `[aria-label="${filter}"]`,
      ...(imports ? { importDeck: ':is(a, button):has-text("Import .deck")' } : {}),
      create: `main header :is(a, button):has-text("${create}")`,
      more: { both: '[aria-label^="More actions for"]', look: ICON_LOOK },
    },
    knownGaps: imports ? {} : { title: "the board has Import .deck, and backgrounds can't be imported yet" },
  })),
  ...[
    ["NewWidgetDialog.dc.html", "/widgets", "New widget", "Create"],
    ["NewEffectDialog.dc.html", "/effects", "New effect", "Create"],
    ["NewBackgroundDialog.dc.html", "/backgrounds", "New background", "Create"],
  ].map(([board, route, name, create]) => ({
    board,
    app: route,
    appOpens: [`main header :is(a, button):has-text("${name}")`],
    boardOpens: name === "New background" ? ['[role=dialog] [role=group] button:has-text("Canvas")'] : [],
    elements: {
      dialog: `[role=dialog]:has(h2:has-text("${name}"))`,
      title: `[role=dialog] h2`,
      titleInput: { both: "[role=dialog] input[type=text]", look: BOX_LOOK },
      cancel: '[role=dialog] :is(a, button):has-text("Cancel")',
      create: `[role=dialog] :is(a, button):has-text("${create}")`,
    },
  })),
  ...[
    ["EffectEditor.dc.html", "/effects/effect.local.user.sparkle", "ee"],
    ["WidgetEditor.dc.html", "/widgets/widget.local.user.clock", "we"],
  ].map(([board, route, prefix]) => ({
    board,
    app: route,
    elements: {
      back: "main header a",
      titleLabel: `label[for="${prefix}-title"]`,
      titleInput: { both: `#${prefix}-title`, look: BOX_LOOK },
      versionInput: { both: `#${prefix}-version`, look: ["fontSize", "fontFamily", "backgroundColor", "borderRadius"] },
      ...(prefix === "ee" ? { linger: { both: "#ee-linger", look: ["fontSize", "backgroundColor", "borderRadius"] } } : { sizes: '[role=group][aria-label="Size"]' }),
    },
  })),
  {
    board: "VideoBackground.dc.html",
    app: "/backgrounds/background.local.user.rain",
    elements: {
      back: "main header a",
      stage: { both: 'section[aria-label="Preview"] > div:first-child', look: ["borderRadius", "borderTopColor"] },
      play: { both: 'button[aria-label="Pause"], button[aria-label="Play"]', look: ["backgroundColor", "borderRadius"] },
      replace: { both: 'button:has-text("Replace file")', look: BOX_LOOK },
      frame: { both: 'button:has-text("Use this frame")', sizeOnly: true, look: BOX_LOOK },
      saved: { both: 'main header button:has-text("Saved")', look: BOX_LOOK },
      apply: { both: 'main header button:has-text("Apply to keyboard")', look: BOX_LOOK },
    },
  },
  {
    board: "ImageBackground.dc.html",
    app: "/backgrounds/background.local.user.mountain-dawn",
    elements: {
      back: "main header a",
      stage: { both: 'section[aria-label="Preview"] > div:first-child', look: ["borderRadius", "borderTopColor"] },
      replace: { both: 'button:has-text("Replace file")', look: BOX_LOOK },
      saved: { both: 'main header button:has-text("Saved")', look: BOX_LOOK },
      apply: { both: 'main header button:has-text("Apply to keyboard")', look: BOX_LOOK },
    },
    knownGaps: { saved: "the board has a Save button, but a replaced picture saves at once" },
  },
  {
    board: "CanvasEditor.dc.html",
    app: "/backgrounds/background.local.user.aurora",
    elements: {
      back: "main header a",
      source: { both: 'section[aria-label="Source"]', anyHeight: true, look: ["borderRadius"] },
      stage: { both: 'section[aria-label="Preview"] > div:first-child', look: ["borderRadius", "borderTopColor"] },
      play: { both: 'section[aria-label="Preview"] button[aria-label="Pause"], section[aria-label="Preview"] button[aria-label="Play"]', look: ["backgroundColor", "borderRadius"] },
      restart: { both: 'button:has-text("Restart")', look: BOX_LOOK },
      keys: { both: 'button:has-text("Keys")', look: BOX_LOOK },
      area: { both: 'button:has-text("Widget area")', look: BOX_LOOK },
      inputs: { both: 'h2:has-text("Inputs, live")', look: TEXT_LOOK },
      apply: { both: 'main header button:has-text("Apply to keyboard")', look: BOX_LOOK },
    },
  },
  {
    board: "KeyboardPageB.dc.html",
    app: "/keyboard",
    elements: {
      title: "main h1",
      software: 'section[aria-label="Software"] h2',
      softwareCard: { both: 'section[aria-label="Software"] > div', look: BOX_LOOK },
      details: { both: 'section[aria-label="Details"] > div', look: BOX_LOOK },
      restore: { both: 'button:has-text("Restore")', sizeOnly: true, look: BOX_LOOK },
    },
    knownGaps: { details: "the board lists the keyboard's system version, which the keyboard doesn't report" },
  },
  {
    board: "KeyTravelSlider.dc.html",
    app: "/keyboard/actuation",
    elements: {
      title: "main h1",
      pause: { both: 'main header button:has-text("Pause")', look: BOX_LOOK },
      keys: { both: 'section[aria-label="Keys"]', anyHeight: true, look: BOX_LOOK },
      slider: { both: "input[type=range]", xOnly: true, look: ["accentColor"] },
      number: { both: 'input[type=number][aria-label="Actuation point"]', xOnly: true, look: BOX_LOOK },
      reset: { both: 'button:has-text("Reset")', xOnly: true, look: BOX_LOOK },
    },
  },
  {
    board: "KeysOverviewTab.dc.html",
    app: "/key-layers",
    elements: {
      title: "main h1",
      preview: 'section[aria-label="Keyboard preview"]',
      firmware: { both: '[aria-label="Firmware layer"]', look: BOX_LOOK },
      layersTitle: 'h2:has-text("Base layers")',
      apply: { board: "main header button.apply", app: "main header button:last-of-type", look: BOX_LOOK },
      tabs: { both: '[aria-label="Overview"]', look: BOX_LOOK },
    },
    height: 1400,
    knownGaps: { apply: "the mock keyboard is up to date, and the board shows Apply" },
  },
  {
    board: "KeySetEditor.dc.html",
    app: "/key-sets/key_set.local.user.obs",
    elements: {
      back: "main header a",
      title: "main h1",
      check: { both: 'main header button:has-text("Check")', look: BOX_LOOK },
      save: { both: 'main header button:has-text("Save")', look: BOX_LOOK },
      editing: { board: '[role=tablist][aria-label="Editing"]', app: '[role=radiogroup][aria-label="Editing"]', look: ["backgroundColor", "borderRadius"] },
      keys: { both: 'section[aria-label="Keys in this set"]', anyHeight: true, look: BOX_LOOK },
      kinds: { board: '[role=tablist][aria-label="Kind of key"]', app: '[role=radiogroup][aria-label="Kind of key"]' },
      add: { both: 'section[aria-label="Keys in this set"] button[aria-label^="Add"]', look: BOX_LOOK },
      search: { board: 'section[aria-label="Keys in this set"] [data-search-box]', app: 'section[aria-label="Keys in this set"] [data-search-box] input', look: ["backgroundColor", "borderRadius"] },
      searchText: { both: 'section[aria-label="Keys in this set"] [data-search-box] input', look: ["textStart"], box: { both: 'section[aria-label="Keys in this set"] [data-search-box] svg' } },
      preview: { both: 'section[aria-label="Preview"]', anyHeight: true, look: BOX_LOOK },
      design: { both: 'section[aria-label="Design"]', look: BOX_LOOK },
      lookButton: { both: 'button[aria-label^="Change look"]', look: ["borderRadius"] },
      keyTitle: { both: "#dk-title", look: BOX_LOOK },
    },
    appOpens: ['[role=radiogroup][aria-label="Kind of key"] input[value="designed"]', '[role=tabpanel] button:has-text("Replay")'],
  },
  {
    board: "LayerEditor.dc.html",
    app: "/layers/music",
    elements: {
      back: { both: 'main header a:has-text("Layers")', look: TEXT_LOOK },
      name: { both: 'input[aria-label="Layer name"]', look: BOX_LOOK },
      save: { both: 'main header button:has-text("Save")', look: BOX_LOOK },
      preview: 'section[aria-label="Layer preview"]',
      slot: { both: "aside section", look: BOX_LOOK, anyHeight: true },
      slotTitle: "aside section h2",
      sets: { both: 'section[aria-label="Key sets in this layer"]', look: BOX_LOOK },
      allKeys: { both: 'section[aria-label="Key sets in this layer"] button[aria-pressed]:has-text("All keys")', look: ["fontSize", "color", "borderRadius"] },
      addSet: { both: ':is(a, button):has-text("Add key set")', look: BOX_LOOK },
      chip: { both: 'button[aria-label^="Drag "]', look: BOX_LOOK },
    },
    boardOpens: ['button[aria-label$=" settings"][aria-pressed="true"]'],
  },
  {
    board: "Main.dc.html",
    app: "/",
    elements: {
      title: "main h1",
      tabs: { both: '[aria-label="Overview"]', look: BOX_LOOK },
      upToDate: { both: 'main header button:has-text("Keyboard up to date")', look: [...BOX_LOOK, "color"] },
      preview: { both: 'section[aria-label="Keyboard preview"]', anyHeight: true },
      aside: { both: "main aside", anyHeight: true, look: [] },
      stream: { both: 'aside section:has(h2:has-text("Stream"))', look: BOX_LOOK },
      streamTitle: 'aside h2:has-text("Stream")',
      background: { both: 'aside section:has(h2:has-text("Background"))', anyHeight: true, look: BOX_LOOK },
      change: { both: 'aside a:has-text("Change")', look: BOX_LOOK },
      options: { both: 'aside button:has-text("Options"), aside a:has-text("Options")', look: BOX_LOOK },
      effect: { both: 'aside section:has(h2:has-text("Key effect"))', sizeOnly: true, look: BOX_LOOK },
      effectEdit: { both: 'aside section:has(h2:has-text("Key effect")) a:has-text("Edit")', xOnly: true, look: BOX_LOOK },
      widgets: { both: 'aside section:has(h2:has-text("Widgets"))', xOnly: true, look: BOX_LOOK },
      widgetRow: { both: 'aside section:has(h2:has-text("Widgets")) button[aria-pressed]', sizeOnly: true, look: ["fontSize", "borderRadius"] },
    },
  },
  {
    board: "GalleryFolder.dc.html",
    app: "/widgets/widget.local.user.clock",
    appOpens: ['[role=tablist] [role=tab]:has-text("Resources")'],
    elements: {
      search: { board: 'input[aria-label="Search resources"], input[type=search]', app: "#rg-search", xOnly: true, look: BOX_LOOK },
      show: { both: '[role=group][aria-label="Show"]', xOnly: true, look: ["backgroundColor", "borderRadius"] },
      addFiles: { both: 'button:has-text("Add files")', xOnly: true, look: BOX_LOOK },
    },
  },
  {
    board: "KeySets.dc.html",
    app: "/key-sets",
    elements: {
      title: "main h1",
      search: SEARCH,
      searchText: SEARCH_TEXT,
      create: { both: 'main header :is(a, button):has-text("New key set")', look: BOX_LOOK },
      card: { both: "main article", anyHeight: true, look: BOX_LOOK },
      name: "main article h2",
      edit: { both: 'main article :is(a, button):has-text("Edit")', look: BOX_LOOK },
    },
  },
  {
    board: "KeySetPage.dc.html",
    app: "/key-sets/key_set.local.user.obs/keys",
    elements: {
      back: 'main a:has-text("Key sets")',
      search: SEARCH,
      searchText: SEARCH_TEXT,
      editCode: { both: 'main header a:has-text("Edit code")', look: BOX_LOOK },
    },
  },
];

const TOLERANCE_PX = 1;

function spec(element, side) {
  if (typeof element === "string") return { box: element, look: element, props: TEXT_LOOK };
  const pick = (s) => s.both ?? s[side];
  return { box: pick(element.box ?? element), look: pick(element), props: element.look ?? TEXT_LOOK, sizeOnly: element.sizeOnly ?? false, anyHeight: element.anyHeight ?? false, xOnly: element.xOnly ?? false };
}

async function read(page, selector, props) {
  const handle = page.locator(selector).first();
  if ((await handle.count()) === 0) return null;
  return handle.evaluate((el, props) => {
    const r = el.getBoundingClientRect();
    const c = getComputedStyle(el);
    const value = (p) => (p === "textStart" ? `${Math.round(r.x + parseFloat(c.paddingLeft))}px` : c[p]);
    return { box: [r.x, r.y, r.width, r.height].map(Math.round), style: Object.fromEntries(props.map((p) => [p, value(p)])) };
  }, props);
}

async function measure(page, url, elements, side, opens) {
  await page.goto(url, { waitUntil: "networkidle" });
  for (const step of opens ?? []) await page.locator(step).first().click();
  await page.waitForTimeout(500);
  const out = {};
  for (const [name, element] of Object.entries(elements)) {
    const { box, look, props, sizeOnly, anyHeight, xOnly } = spec(element, side);
    const boxed = await read(page, box, []);
    const looked = await read(page, look, props);
    const measured = boxed && (sizeOnly ? boxed.box.slice(2) : anyHeight ? boxed.box.slice(0, 3) : xOnly ? [boxed.box[0], boxed.box[2]] : boxed.box);
    out[name] = boxed && looked ? { box: measured, style: looked.style } : null;
  }
  return out;
}

const browser = await chromium.launch({ executablePath: process.env.PW_CHROME || undefined });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
const problems = [];
const gaps = [];
for (const { board, app: route, appOpens, boardOpens, elements, knownGaps = {}, height = 900 } of PAGES) {
  await page.setViewportSize({ width: 1440, height });
  const b = await measure(page, new URL(board, boards).href, elements, "board", boardOpens);
  const a = await measure(page, new URL(route, app).href, elements, "app", appOpens);
  for (const name of Object.keys(elements)) {
    if (knownGaps[name]) {
      gaps.push(`${board} ${name}: ${knownGaps[name]}`);
      continue;
    }
    if (!b[name] || !a[name]) {
      problems.push(`${board} ${name}: missing on the ${b[name] ? "app" : "board"}`);
      continue;
    }
    if (b[name].box.some((v, i) => Math.abs(v - a[name].box[i]) > TOLERANCE_PX)) problems.push(`${board} ${name}: board ${b[name].box} app ${a[name].box}`);
    for (const [p, v] of Object.entries(b[name].style)) if (v !== a[name].style[p]) problems.push(`${board} ${name} ${p}: board ${v} app ${a[name].style[p]}`);
  }
}
await browser.close();
if (gaps.length) console.log(`Known gaps, not checked:\n${gaps.join("\n")}`);
if (problems.length) {
  console.error(problems.join("\n"));
  process.exit(1);
}
console.log(`Boards match the app: ${PAGES.map((p) => p.board).join(", ")}.`);
