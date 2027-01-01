import { useState } from "react";
import { useParams } from "react-router";
import { ButtonLink, Inline, Input, QuietLink, Stack, Text, Title } from "../ui";
import { KeyFaceTile } from "../components/KeyFaceTile";
import { Problem } from "../components/Problem";
import { itemsOf, keysLabel, useFaces, useKeySets, whatKeyDoes } from "../keyLayers";
import { describeLibraryError } from "../libraryErrors";
import { matchesQuery } from "../search";
import { t } from "../texts";

/** Every key of one key set, with what it shows and what pressing it does. */
export function KeySetPage() {
  const { id = "" } = useParams();
  const listed = useKeySets();
  const sets = itemsOf(listed);
  const faceOf = useFaces(sets);
  const [query, setQuery] = useState("");
  const set = sets.find((s) => s.id === id);
  if (listed.state === "failed") return <Problem>{describeLibraryError(listed.error)}</Problem>;
  if (!set) return listed.state === "ready" ? <Problem>{describeLibraryError({ kind: "not_found", id })}</Problem> : null;

  const shown = set.keys.filter((k) => matchesQuery(query, k.title));

  return (
    <Stack gap="lg">
      <QuietLink to="/key-sets">
        <svg width="14" height="14" viewBox="0 0 14 14" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
          <path d="M9 2L4 7l5 5" />
        </svg>
        {t("common.keySets")}
      </QuietLink>
      <Inline gap="lg" wrap as="header">
        <Title>{set.title}</Title>
        <Text size="sm" tone="muted">
          {keysLabel(set.keys.length)}
        </Text>
        <div className="flex-1" />
        <Input type="search" variant="search" style={{ width: 280, flex: "none" }} value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t("keySets.searchCount", { count: set.keys.length })} aria-label={t("keySets.searchKeys")} />
        <ButtonLink to={`/key-sets/${set.id}`}>{t("keySets.editCode")}</ButtonLink>
      </Inline>
      {set.problem && <Problem>{set.problem}</Problem>}
      <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(240px, 1fr))", gap: "var(--space-md)" }}>
        {shown.map((key) => (
          <Inline gap="md" className="rounded-lg border border-line bg-surface p-md" key={key.id}>
            <KeyFaceTile face={faceOf(set.id, key.id)} title={key.title} size="big" />
            <Stack gap="0" className="min-w-0">
              <Text weight="semibold" size="sm">
                {key.title}
              </Text>
              <Text size="xs" tone="muted">
                {whatKeyDoes(key)}
              </Text>
            </Stack>
          </Inline>
        ))}
      </div>
      {query.trim() && shown.length === 0 && <Text tone="faint">{t("keySets.noKeysMatch", { query })}</Text>}
    </Stack>
  );
}
