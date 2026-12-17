import { chromium } from "@playwright/test";

const [boards, app] = process.argv.slice(2);
if (!boards || !app) throw new Error("usage: node scripts/compare-boards.mjs <boards URL> <mock app URL>");

const TEXT_LOOK = ["fontSize", "fontWeight", "color", "backgroundColor", "borderRadius"];
const BOX_LOOK = ["backgroundColor", "borderRadius"];
const ICON_LOOK = ["color", "backgroundColor", "borderRadius"];

/** The board draws the search as a styled label around a bare input; Mantine styles the input inside a bare wrapper. */
const SEARCH = { board: "[data-search-box]", app: "[data-search-box] input", look: BOX_LOOK, box: { both: "[data-search-box]" } };

const PAGES = [
  {
    board: "LayersLibrary.dc.html",
    app: "/layers",
    elements: {
      title: "h1",
      search: SEARCH,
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
      filter: `[aria-label="${filter}"]`,
      ...(imports ? { importDeck: ':is(a, button):has-text("Import .deck")' } : {}),
      create: `main header :is(a, button):has-text("${create}")`,
      more: { both: '[aria-label^="More actions for"]', look: ICON_LOOK },
    },
  })),
];

const TOLERANCE_PX = 1;

function spec(element, side) {
  if (typeof element === "string") return { box: element, look: element, props: TEXT_LOOK };
  const pick = (s) => s.both ?? s[side];
  return { box: pick(element.box ?? element), look: pick(element), props: element.look ?? TEXT_LOOK };
}

async function read(page, selector, props) {
  const handle = page.locator(selector).first();
  if ((await handle.count()) === 0) return null;
  return handle.evaluate((el, props) => {
    const r = el.getBoundingClientRect();
    const c = getComputedStyle(el);
    return { box: [r.x, r.y, r.width, r.height].map(Math.round), style: Object.fromEntries(props.map((p) => [p, c[p]])) };
  }, props);
}

async function measure(page, url, elements, side) {
  await page.goto(url, { waitUntil: "networkidle" });
  await page.waitForTimeout(500);
  const out = {};
  for (const [name, element] of Object.entries(elements)) {
    const { box, look, props } = spec(element, side);
    const boxed = await read(page, box, []);
    const looked = await read(page, look, props);
    out[name] = boxed && looked ? { box: boxed.box, style: looked.style } : null;
  }
  return out;
}

const browser = await chromium.launch({ executablePath: process.env.PW_CHROME || undefined });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
const problems = [];
for (const { board, app: route, elements } of PAGES) {
  const b = await measure(page, new URL(board, boards).href, elements, "board");
  const a = await measure(page, new URL(route, app).href, elements, "app");
  for (const name of Object.keys(elements)) {
    if (!b[name] || !a[name]) {
      problems.push(`${board} ${name}: missing on the ${b[name] ? "app" : "board"}`);
      continue;
    }
    if (b[name].box.some((v, i) => Math.abs(v - a[name].box[i]) > TOLERANCE_PX)) problems.push(`${board} ${name}: board ${b[name].box} app ${a[name].box}`);
    for (const [p, v] of Object.entries(b[name].style)) if (v !== a[name].style[p]) problems.push(`${board} ${name} ${p}: board ${v} app ${a[name].style[p]}`);
  }
}
await browser.close();
if (problems.length) {
  console.error(problems.join("\n"));
  process.exit(1);
}
console.log(`Boards match the app: ${PAGES.map((p) => p.board).join(", ")}.`);
