import { useEffect, useRef } from "react";
import { accept, differencesOf, headingOf, refuse, showInOverview, useApplyRequest } from "../applyRequest";
import type { ApplyQuestion, ChangeRow, ChangeSection } from "../bindings";
import { useUpdating } from "../keyboardUpdate";
import { Button, ButtonRow, Dialog, Inline, Stack, Surface, Text, type TextTone } from "../ui";
import { Problem } from "./Problem";

/** Over every page while an AI asks to apply something. */
export function ApplyRequestDialog({ toOverview }: { toOverview: () => void }) {
  const question = useApplyRequest((s) => s.question);
  return question && <QuestionDialog key={question.id} question={question} toOverview={toOverview} />;
}

function QuestionDialog({ question, toOverview }: { question: ApplyQuestion; toOverview: () => void }) {
  const { stage } = question;
  const applying = stage.state === "applying";
  const updating = useUpdating();
  const notNow = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!applying) notNow.current?.focus();
  }, [applying]);

  const close = () => {
    if (!applying) void refuse(question);
  };
  return (
    <Dialog title="An AI wants to change your keyboard" width={480} onClose={close}>
      {stage.state === "asking" && stage.changed && <Text tone="muted">Your library changed since the AI asked. This is what it would apply now.</Text>}
      <Stack gap="lg" className="overflow-y-auto" style={{ maxHeight: "60vh" }}>
        {question.change.sections.map((section) => (
          <Section key={headingOf(section.part)} section={section} />
        ))}
      </Stack>
      {stage.state === "failed" && <Problem>{stage.why}</Problem>}
      <ButtonRow>
        <Button ref={notNow} disabled={applying} onClick={close}>
          Not now
        </Button>
        <Button disabled={applying} onClick={() => void showInOverview(question, toOverview)}>
          Show in Overview
        </Button>
        <Button variant="primary" disabled={applying || updating} onClick={() => void accept(question)}>
          {applying ? "Applying…" : "Apply to keyboard"}
        </Button>
      </ButtonRow>
    </Dialog>
  );
}

function Section({ section: { part, rows } }: { section: ChangeSection }) {
  return (
    <Stack as="section" gap="sm" aria-label={headingOf(part)}>
      <Text as="h3" size="sm" tone="muted" weight="regular">
        {headingOf(part)}
      </Text>
      <Surface className="bg-sunken">
        {rows.map((row, at) => (
          <Row key={at} row={row} first={at === 0} />
        ))}
      </Surface>
    </Stack>
  );
}

function toneOf({ differences }: ChangeRow): TextTone {
  if (differences.includes("added")) return "ok";
  return differences.includes("removed") ? "danger" : "muted";
}

function Row({ row, first }: { row: ChangeRow; first: boolean }) {
  const removed = row.differences.includes("removed");
  return (
    <Inline gap="lg" className="min-h-control-row px-lg" style={first ? undefined : { borderTop: "1px solid var(--line)" }}>
      <Text as="span" truncate tone={removed ? "faint" : undefined} className={removed ? "line-through" : undefined}>
        {row.name}
      </Text>
      {row.controlled && !row.differences.includes("now_controlled") && (
        <Text as="span" size="sm" tone="muted">
          Controlled
        </Text>
      )}
      <Text as="span" size="sm" tone={toneOf(row)} className="ml-auto shrink-0">
        {differencesOf(row)}
      </Text>
    </Inline>
  );
}
