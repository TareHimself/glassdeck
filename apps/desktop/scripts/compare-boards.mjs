import { chromium } from "@playwright/test";

const [boards, app] = process.argv.slice(2);
if (!boards || !app) throw new Error("usage: node scripts/compare-boards.mjs <boards URL> <mock app URL>");

const PAGES = [
  {
    board: "LayersLibrary.dc.html",
    app: "/layers",
    elements: { title: "h1", search: "input[type=search]", newLayer: ":is(a, button):has-text(\"New layer\")", card: "article", edit: "[aria-label^=\"Edit \"]", delete: "[aria-label^=\"Delete \"]" },
  },
];

const TOLERANCE_PX = 1;
const MEASURED = ["fontSize", "fontWeight", "color", "backgroundColor", "borderRadius"];

async function measure(page, url, elements) {
  await page.goto(url, { waitUntil: "networkidle" });
  await page.waitForTimeout(500);
  const out = {};
  for (const [name, selector] of Object.entries(elements)) {
    const handle = page.locator(selector).first();
    out[name] = await handle.evaluate((el, props) => {
      const r = el.getBoundingClientRect();
      const c = getComputedStyle(el);
      return { box: [r.x, r.y, r.width, r.height].map(Math.round), style: Object.fromEntries(props.map((p) => [p, c[p]])) };
    }, MEASURED);
  }
  return out;
}

const browser = await chromium.launch({ executablePath: process.env.PW_CHROME || undefined });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
const problems = [];
for (const { board, app: route, elements } of PAGES) {
  const b = await measure(page, new URL(board, boards).href, elements);
  const a = await measure(page, new URL(route, app).href, elements);
  for (const name of Object.keys(elements)) {
    const off = b[name].box.map((v, i) => Math.abs(v - a[name].box[i]));
    if (off.some((d) => d > TOLERANCE_PX)) problems.push(`${board} ${name}: board ${b[name].box} app ${a[name].box}`);
    for (const p of MEASURED) if (b[name].style[p] !== a[name].style[p]) problems.push(`${board} ${name} ${p}: board ${b[name].style[p]} app ${a[name].style[p]}`);
  }
}
await browser.close();
if (problems.length) {
  console.error(problems.join("\n"));
  process.exit(1);
}
console.log(`Boards match the app: ${PAGES.map((p) => p.board).join(", ")}.`);
