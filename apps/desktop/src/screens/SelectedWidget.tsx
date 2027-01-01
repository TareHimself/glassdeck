import { useEffect, useState } from "react";
import { BACK_TO_OVERVIEW } from "../components/PageHeader";
import { commands, type ThemeWidget, type Value, type WidgetSummary } from "../bindings";
import { describeLibraryError } from "../libraryErrors";
import { useChooseSecret } from "../secrets";
import { OptionControls } from "../components/OptionControls";
import { Button, ButtonLink, Card, Inline, Text, Title } from "../ui";
import { editorClass } from "../components/EditorParts";
import { CONFIG_SCRIPT, useOptionsPanel } from "../sourceEditor";
import { t } from "../texts";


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
  if (source.state === "failed") return <Text className={editorClass.failed}>{source.reason}</Text>;
  if (source.state !== "ready") return null;
  return <ReadOptions id={id} source={source.source} chosen={chosen} onChange={onChange} />;
}

function ReadOptions({ id, source, chosen, onChange }: { id: string; source: string; chosen: Record<string, Value>; onChange: (chosen: Record<string, Value>) => void }) {
  const panel = useOptionsPanel(id, source, chosen);
  const secret = useChooseSecret(id);
  if (!panel) return null;
  if (panel.state === "failed") return <Text className={editorClass.failed}>{t("errors.optionsUnreadable")}</Text>;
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
      {t("overview.thisWidgetHasNoOptions")}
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
          {t("common.remove")}
        </Button>
        {summary && (
          <ButtonLink size="compact" to={`/widgets/${widget.package}`} state={BACK_TO_OVERVIEW}>
            {t("common.edit")}
          </ButtonLink>
        )}
      </Inline>
      {!summary ? (
        <Text className={editorClass.failed}>{t("overview.widgetMissing", { package: widget.package })}</Text>
      ) : summary.has_options ? (
        <Options id={widget.package} chosen={widget.options ?? {}} onChange={onOptions} />
      ) : (
        <NoOptions />
      )}
    </Card>
  );
}
