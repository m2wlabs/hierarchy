"use client";

import { useState, type ReactNode } from "react";

export type SwitchProps = {
  label?: ReactNode;
  checked?: boolean;
  defaultChecked?: boolean;
  disabled?: boolean;
  onChange?: (checked: boolean) => void;
  className?: string;
  "aria-label"?: string;
  id?: string;
};

export default function Switch({
  label,
  checked,
  defaultChecked = false,
  disabled = false,
  onChange,
  className = "",
  "aria-label": ariaLabel,
  id,
}: SwitchProps) {
  const [internal, setInternal] = useState(defaultChecked);
  const isChecked = checked ?? internal;

  const toggle = () => {
    if (disabled) return;
    const next = !isChecked;
    if (checked === undefined) setInternal(next);
    onChange?.(next);
  };

  return (
    <button
      type="button"
      id={id}
      role="switch"
      aria-checked={isChecked}
      aria-label={ariaLabel ?? (typeof label === "string" ? label : undefined)}
      disabled={disabled}
      className={`h-switch${disabled ? " h-switch--disabled" : ""}${className ? ` ${className}` : ""}`}
      onClick={toggle}
    >
      <span className="h-switch__track">
        <span className="h-switch__knob" />
      </span>
      {label !== undefined ? <span className="h-switch__label">{label}</span> : null}
    </button>
  );
}
