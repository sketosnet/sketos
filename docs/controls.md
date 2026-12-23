# Shared UI controls

`web/controls.js` is the shared UI library. It has no runtime dependencies.
`web/style.css` supplies theme-aware styling. Application setup configures icon,
error-reporting and before-action hooks with `UIControls.configure`.

- `field(form, label, name, value, type)` creates a labelled field and returns
  its input. Password visibility belongs to this component; account-specific
  length, pattern and autocomplete rules belong to the page.
- `button(label, action, className, icon)` handles async pending/error states.
- `submit(form, label, action, pendingLabel)` reads form values before disabling
  controls and restores them after a failed action.
- `toggle({label, checked, disabled, onChange})` returns `{element, input}`.
  Async changes disable the switch while pending and roll it back on failure.
- `select({label, name, value, options, ariaLabel, disabled, onChange})` returns
  `{element, input, trigger, close}`. Options have `label`, `value` and optional
  `disabled`. The native input remains the source of truth for form submission;
  the visible combobox and aligned popover are custom controls.
- `multiSelect(options)` uses the same component with array values and multiple
  selections. It leaves the popup open while toggling choices.

Selects support arrow keys, Home/End, Page Up/Down, type-ahead, Enter/Space,
Escape, Tab and pointer selection. Escape preserves the previous selection.
Popovers stay aligned with the field, constrain to the viewport, and dismiss
outside or when removed from the page. Dialog dismissal respects nested popovers.

Run `scripts/test-controls.py` in the UI venv for interaction checks. The full
console test covers Storage volume selection, app access, version history,
password fields, Network switch cancellation and unchanged-hostname saving.
Native authorization is never invoked by these tests.
