"use client";

import type { ReactNode } from "react";

export type RadioProps = {
  label?: ReactNode;
  checked?: boolean;
  disabled?: boolean;
  onChange?: (checked: boolean) => void;
  name?: string;
  className?: string;
};

export default function Radio({
  label,
  checked = false,
  disabled = false,
  onChange,
  name,
  className = "",
}: RadioProps) {
  return (
    <button
      type="button"
      role="radio"
      aria-checked={checked}
      disabled={disabled}
      data-name={name}
      className={`h-choice h-choice--radio${disabled ? " h-choice--disabled" : ""}${className ? ` ${className}` : ""}`}
      onClick={() => {
        if (!disabled) onChange?.(true);
      }}
    >
      <span className="h-choice__box">{checked ? <span className="h-choice__dot" /> : null}</span>
      {label !== undefined ? <span className="h-choice__label">{label}</span> : null}
    </button>
  );
}
