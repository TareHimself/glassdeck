import { useState } from "react";
import { Link, useParams } from "react-router";
import { Anchor, Box, Group, Stack, Text, Title } from "@mantine/core";
import { ButtonLink } from "../components/Button";
import { Input } from "../components/Input";
import { BuiltInPill, KeyFaceTile } from "../components/KeyFaceTile";
import { Problem } from "../components/Problem";
import { itemsOf, keysLabel, useFaces, useKeySets, whatKeyDoes } from "../keyLayers";
import { describeLibraryError } from "../library";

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

  const q = query.trim().toLowerCase();
  const shown = set.keys.filter((k) => !q || k.title.toLowerCase().includes(q));

  return (
    <Stack gap="lg">
      <Anchor component={Link} to="/key-sets" fz="sm" c="dimmed" style={{ alignSelf: "flex-start", display: "flex", alignItems: "center", gap: "var(--space-sm)" }}>
        <svg width="14" height="14" viewBox="0 0 14 14" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
          <path d="M9 2L4 7l5 5" />
        </svg>
        Key sets
      </Anchor>
      <Group component="header" gap="lg">
        <Title order={1}>{set.title}</Title>
        {set.built_in && <BuiltInPill size="big" />}
        <Text fz="sm" c="dimmed">
          {keysLabel(set.keys.length)}
        </Text>
        <Box flex={1} />
        <Input type="search" variant="search" style={{ width: 280, flex: "none" }} value={query} onChange={(e) => setQuery(e.target.value)} placeholder={`Search ${set.keys.length} keys`} aria-label="Search keys" />
        {!set.built_in && <ButtonLink to={`/key-sets/${set.id}`}>Edit code</ButtonLink>}
      </Group>
      {set.problem && <Problem>{set.problem}</Problem>}
      <Box style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(240px, 1fr))", gap: "var(--space-md)" }}>
        {shown.map((key) => (
          <Group key={key.id} gap="md" wrap="nowrap" p="md" bg="var(--surface)" style={{ border: "1px solid var(--line)", borderRadius: "var(--radius-lg)" }}>
            <KeyFaceTile face={faceOf(set.id, key.id)} title={key.title} size="big" />
            <Stack gap={0} miw={0}>
              <Text fw={600} fz="sm">
                {key.title}
              </Text>
              <Text fz="xs" c="dimmed">
                {whatKeyDoes(set, key)}
              </Text>
            </Stack>
          </Group>
        ))}
      </Box>
      {q && shown.length === 0 && <Text c="var(--faint)">No keys match “{query}”</Text>}
    </Stack>
  );
}
