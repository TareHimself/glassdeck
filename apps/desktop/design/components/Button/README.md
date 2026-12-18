# Button

A button runs one action. `btn` is the default; add one modifier for its job.

- `filled`: the one main action in view, such as Apply to keyboard or Save. One per screen.
- No modifier: other actions.
- `small` (`control-sm` tall) in toolbars and card footers; `compact` inside rows and cards.
- `danger` for deleting; `danger solid` only in the dialog that confirms it.
- `done` for a finished state, such as Saved or Keyboard up to date. It's disabled and muted.
- `attention` when an update waits on the person.

Labels are a verb and an object, in sentence case. The app's version is `Button` in `src/components/Button.tsx`.
