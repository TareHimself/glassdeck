import { create } from "zustand";
import { sendTheme } from "./applying";
import { commands, events, type ApplyFailure, type ApplyQuestion, type ChangeRow, type Difference, type Pressed, type SetupChange, type Theme, type ThemePart } from "./bindings";
import { replaceDraft } from "./draft";
import { activeTheme, useGlassdeckd } from "./glassdeckd";
import { t } from "./texts";

/** What an AI asks to apply, as the app last told it: only the app decides how far that is. */
export const useApplyRequest = create<{ question: ApplyQuestion | null }>(() => ({ question: null }));

/** Of the newest question so far. The app counts up, so a lower one is late news. */
let newest = -1;

function show(question: ApplyQuestion) {
  if (question.id < newest) return;
  newest = question.id;
  useApplyRequest.setState({ question });
}

/** The next question may be there already. */
function hide(id: number) {
  if (useApplyRequest.getState().question?.id === id) useApplyRequest.setState({ question: null });
}

export async function followApplyRequests() {
  await events.applyQuestion.listen(({ payload }) => {
    if (payload.id > newest) show(payload);
  });
  const open = await commands.openApplyQuestion();
  if (open) show(open);
}

function withPart(theme: Theme, part: ThemePart, wanted: Theme): Theme {
  switch (part) {
    case "key_layers":
      return { ...theme, stacks: { ...theme.stacks, base: wanted.stacks?.base } };
    case "fn_layers":
      return { ...theme, stacks: { ...theme.stacks, fn: wanted.stacks?.fn } };
    case "controller":
      return { ...theme, stacks: { ...theme.stacks, controller: wanted.stacks?.controller } };
    case "background":
      return { ...theme, background: wanted.background };
    case "key_effect":
      return { ...theme, effect: wanted.effect };
    case "widgets":
      return { ...theme, widgets: wanted.widgets };
  }
}

/** `theme` with the parts that the AI changes. */
function withChange(theme: Theme, { wanted, parts }: SetupChange): Theme {
  return parts.reduce((changed, part) => withPart(changed, part, wanted), theme);
}

/** Shows what the app makes of it. False if it wasn't taken, and then nothing may be done with the question. */
async function press({ id }: ApplyQuestion, pressed: Pressed): Promise<boolean> {
  const { taken, open } = await commands.pressInApplyQuestion(id, pressed);
  if (open) show(open);
  else hide(id);
  return taken;
}

export async function accept(question: ApplyQuestion) {
  if (!(await press(question, { pressed: "apply" }))) return;
  const { change } = question;
  const theme = withChange(activeTheme(useGlassdeckd.getState()) ?? change.wanted, change);
  const why = await sendTheme(theme).catch((error: unknown) => String(error));
  if (why === null) replaceDraft((draft) => draft && withChange(draft, change));
  await press(question, why === null ? { pressed: "applied" } : { pressed: "apply_failed", why: { type: "refused", shown: why } });
}

export function whyNotApplied(why: ApplyFailure): string {
  switch (why.type) {
    case "refused":
      return why.shown;
    case "cant_apply_now":
      return t("applyRequest.cantApplyNow");
    case "window_reloaded":
      return t("applyRequest.windowReloaded");
  }
}

export const refuse = (question: ApplyQuestion) => press(question, { pressed: "close" });

export async function showInOverview(question: ApplyQuestion, toOverview: () => void) {
  if (!(await press(question, { pressed: "show_in_overview" }))) return;
  const { change } = question;
  replaceDraft((draft) => withChange(draft ?? activeTheme(useGlassdeckd.getState()) ?? change.wanted, change));
  toOverview();
}

const HEADINGS: Record<ThemePart, string> = {
  key_layers: t("applyRequest.keyLayersTopFirst"),
  fn_layers: t("applyRequest.fnLayersTopFirst"),
  controller: t("common.controller"),
  background: t("common.background"),
  key_effect: t("common.keyEffect"),
  widgets: t("common.widgets"),
};

export const headingOf = (part: ThemePart | null): string => (part === null ? t("common.keySets") : HEADINGS[part]);

const DIFFERENCES: Record<Difference, string> = {
  added: t("applyRequest.added"),
  removed: t("applyRequest.removed"),
  moved: t("applyRequest.moved"),
  resized: t("applyRequest.resized"),
  new_options: t("applyRequest.newOptions"),
  now_controlled: t("applyRequest.setToControlled"),
  now_always_on: t("applyRequest.setToAlwaysOn"),
  now_on_pc: t("applyRequest.nowOnThisDevice"),
  now_on_keyboard: t("applyRequest.nowOnTheKeyboard"),
  new_version: t("applyRequest.newVersion"),
  not_on_keyboard: t("applyRequest.notOnTheKeyboard"),
};

/** Such as "Moved, new version". */
export function differencesOf({ differences }: ChangeRow): string {
  return differences.map((difference, at) => (at === 0 ? DIFFERENCES[difference] : DIFFERENCES[difference].charAt(0).toLowerCase() + DIFFERENCES[difference].slice(1))).join(", ");
}
