# Glassdeck

Glassdeck is the desktop app for a keyboard with a glass screen across its top. The app is dark, quiet and dense: the keyboard and its screen are the colourful part, and the interface around them stays out of the way.

This system is built from the app's own code, so the boards and the app use the same values. Don't edit it here. Change `apps/desktop/src/tokens.json`, `apps/desktop/src/ui/looks.ts` or `apps/desktop/design/ui.css` in the repository and run the sync again.

## Colour

- One dark theme. Everything sits on `bg`. Cards and papers are `surface`. Inputs and segmented controls are `sunken`, set into the surface around them.
- Text is `ink`. Secondary text is `muted`. Fine print is `faint`: use it only for text nobody has to read at a glance, since it's below 4.5:1 on every ground (4.4:1 on `bg`, 4.0:1 on `surface`).
- `accent` (blue) marks the one thing to do next: the primary button, a focus ring, a selected key. Never more than one filled accent button in view.
- State colours mean one thing each: `ok` saved or up to date, `warn` worth a look, `danger` deletes and errors, `attention` an update waiting on the person.
- Borders: `line` for cards and dividers, `line-strong` for controls.

## Type

- Inter for the interface, JetBrains Mono for ids, paths and code.
- Use the text styles, not sizes: `title` for page titles, `heading` for dialogs, `subheading` for card titles, `body` for text, `strong` for names, `label` and `small` for secondary lines, `caption` for counts.
- Text is plain and short. No filler, no exclamation marks.

## Space and shape

- Spacing comes from `space-xs` to `space-xl` (4 to 24px). Cards pad with `space-lg`; page sections are `space-lg` apart.
- Corners are rounded on everything you can click or that holds content: `radius-lg` for buttons, `radius-xl` for cards, `radius-md` for inputs. Structural dividers stay square.
- Controls are `control-md` (44px) tall, small ones `control-sm` (36px).

## On a canvas

Boards link this system's `tokens.css` and `components/bundle.css`. The component classes in `bundle.css` (`btn`, `icon-btn`, `input`, `search-box`, `segments`, `card` and the rest) are compiled from the same class lists as the app's components, so a board button is drawn exactly like the app's. Add a modifier for a variant: `btn small`, `btn filled`, `btn danger solid`, `icon-btn boxed`, `segments compact`. Layout helpers such as `page`, `paper` and `nav-item` are written for boards. Use those and the token variables; don't write colours or sizes into a board.
