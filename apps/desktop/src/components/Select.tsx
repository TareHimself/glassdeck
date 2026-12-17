import { Select as MantineSelect } from "@mantine/core";

export type SelectOption = { value: string; label: string };

/** Mantine reads "" as nothing chosen, so every value is prefixed to let "" be a real choice. */
const toItem = (value: string) => `v:${value}`;
const fromItem = (item: string) => item.slice(2);

export function Select({
  value,
  options,
  onChange,
  label,
  id,
  mono = false,
  className,
}: {
  value: string;
  options: SelectOption[];
  onChange: (value: string) => void;
  label?: string;
  id?: string;
  mono?: boolean;
  className?: string;
}) {
  return (
    <MantineSelect
      id={id}
      aria-label={label}
      className={className}
      value={toItem(value)}
      onChange={(item) => {
        if (item !== null) onChange(fromItem(item));
      }}
      data={options.map((option) => ({ value: toItem(option.value), label: option.label }))}
      allowDeselect={false}
      withCheckIcon={false}
      ff={mono ? "monospace" : undefined}
      comboboxProps={{ offset: 6, transitionProps: { duration: 0 } }}
    />
  );
}
