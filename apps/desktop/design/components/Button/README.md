# Button

A button runs one action. Pick one variant, then one size.

## Variants

| Variant | Class | Use |
| --- | --- | --- |
| Primary | `btn filled` | The one main action in view, such as Save. One per screen. |
| Secondary | `btn` | Every other action. The default. |
| Quiet | `btn quiet` | Low-weight actions beside a stronger one, such as Cancel. |
| Danger | `btn danger` | Deletes. |

## Sizes

| Size | Class | Use |
| --- | --- | --- |
| Default | no class | Page headers and dialogs. |
| Row | `row` | Setting rows. |
| Compact | `compact` | Inside rows and cards. |
| Small | `small` | Toolbars and card footers. |

## Status looks

These say what state something is in. Don't pick them for a plain action.

- `filled saved`: just saved.
- `done`: finished, such as Keyboard up to date.
- `attention`: an update waits on the person.
- `warn-outline`: goes ahead despite a warning.
- `danger solid`: only in the dialog that confirms a delete.

Labels are a verb and an object, in sentence case. The app's version is `Button` in `src/ui/Button.tsx`.
