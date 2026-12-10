import { transition, focusRing } from "./ui";

/**
 * Windows-style toggle switch. `role="switch"` keeps it operable and
 * announced correctly; the knob stays white on both themes because it sits on
 * a coloured track, not on a surface.
 */
export function Switch({
  checked,
  disabled,
  onChange,
  label,
}: {
  checked: boolean;
  disabled?: boolean;
  onChange: (checked: boolean) => void;
  /** Accessible name when the switch is not inside a labelled row. */
  label?: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={`relative h-6 w-11 shrink-0 rounded-full ${transition} ${focusRing} ${
        checked ? "bg-brand" : "bg-gray-300"
      } ${disabled ? "pointer-events-none opacity-50" : ""}`}
    >
      <span
        aria-hidden
        className={`absolute left-0.5 top-0.5 h-5 w-5 rounded-full bg-white shadow-[0_1px_3px_rgba(0,0,0,0.22)] ${transition} ${
          checked ? "translate-x-5" : "translate-x-0"
        }`}
      />
    </button>
  );
}
