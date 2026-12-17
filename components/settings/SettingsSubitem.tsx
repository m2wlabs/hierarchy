"use client";

export type SettingsSubitemProps = {
  label?: string;
  selected?: boolean;
  onClick?: () => void;
  className?: string;
};

export default function SettingsSubitem({
  label = "Subitem",
  selected = false,
  onClick,
  className = "",
}: SettingsSubitemProps) {
  return (
    <button
      type="button"
      className={`h-settings-subitem${selected ? " is-selected" : ""}${className ? ` ${className}` : ""}`}
      aria-current={selected ? "true" : undefined}
      onClick={onClick}
    >
      <span className="h-settings-subitem__marker" aria-hidden="true" />
      <span className="h-settings-subitem__label">{label}</span>
    </button>
  );
}
