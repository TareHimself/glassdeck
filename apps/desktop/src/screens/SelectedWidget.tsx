import { useEffect, useState } from "react";
import { BACK_TO_OVERVIEW } from "../components/PageHeader";
import { commands, type OptionsPanel, type ThemeWidget, type Value, type WidgetSummary } from "../bindings";
import { describeLibraryError } from "../library";
import { useChooseSecret, useSecrets } from "../secrets";
import { OptionControls } from "../components/OptionControls";
import { Button, ButtonLink, Card, Inline, Text, Title } from "../ui";
import { editorClass } from "../components/EditorParts";

const CONFIG_SCRIPT = "config.luau";

/** The selected widget's `config.luau`, read once per widget. */
function useOptionsSource(id: string): { state: "loading" } | { state: "ready"; source: string } | { state: "failed"; reason: string } {
  const [source, setSource] = useState<ReturnType<typeof useOptionsSource>>({ state: "loading" });
  useEffect(() => {
    let current = true;
    setSource({ state: "loading" });
    void commands.readWidget(id).then((result) => {
      if (!current) return;
      if (result.status === "error") return setSource({ state: "failed", reason: describeLibraryError(result.error) });
      setSource({ state: "ready", source: result.data.files.find((f) => f.name === CONFIG_SCRIPT)?.text ?? "" });
    });
    return () => {
      current = false;
    };
  }, [id]);
  return source;
}

function Options({ id, chosen, onChange }: { id: string; chosen: Record<string, Value>; onChange: (chosen: Record<string, Value>) => void }) {
  const source = useOptionsSource(id);
  const [panel, setPanel] = useState<OptionsPanel | null>(null);
  const chosenKey = JSON.stringify(chosen);
  const secretsChosen = useSecrets((s) => s.chosen);
  const secret = useChooseSecret(id);
  useEffect(() => {
    if (source.state !== "ready") return;
    let current = true;
    void commands.widgetOptions(id, source.source, chosen).then((p) => current && setPanel(p));
    return () => {
      current = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [source, chosenKey, secretsChosen]);

  if (source.state === "failed") return <Text className={editorClass.failed}>{source.reason}</Text>;
  if (!panel) return null;
  if (panel.state === "failed") return <Text className={editorClass.failed}>{panel.reason}</Text>;
  if (panel.items.length === 0) return <NoOptions />;
  return (
    <>
      {secret.problem && <Text className={editorClass.failed}>{secret.problem}</Text>}
      <OptionControls items={panel.items} chosen={chosen} onChange={(path, value) => onChange({ ...chosen, [path]: value })} onSecret={secret.choose} />
    </>
  );
}

function NoOptions() {
  return (
    <Text size="sm" tone="muted">
      This widget has no options.
    </Text>
  );
}

export function SelectedWidget({
  widget,
  summary,
  onOptions,
  onRemove,
}: {
  widget: ThemeWidget;
  summary: WidgetSummary | undefined;
  onOptions: (chosen: Record<string, Value>) => void;
  onRemove: () => void;
}) {
  return (
    <Card>
      <Inline gap="md">
        <Title level={2} className="flex-1 min-w-0 text-lg font-semibold">
          {summary?.title ?? widget.package}
        </Title>
        <Button size="compact" variant="danger" onClick={onRemove}>
          Remove
        </Button>
        {summary && (
          <ButtonLink size="compact" to={`/widgets/${widget.package}`} state={BACK_TO_OVERVIEW}>
            Edit
          </ButtonLink>
        )}
      </Inline>
      {!summary ? (
        <Text className={editorClass.failed}>{widget.package} isn't in the library</Text>
      ) : summary.has_options ? (
        <Options id={widget.package} chosen={widget.options ?? {}} onChange={onOptions} />
      ) : (
        <NoOptions />
      )}
    </Card>
  );
}
