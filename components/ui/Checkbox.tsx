"use client";

import { useState, type ReactNode } from "react";
import { TablerIcon } from "./Icon";

export type CheckboxProps = {
  label?: ReactNode;
  checked?: boolean;
  defaultChecked?: boolean;
  indeterminate?: boolean;
  disabled?: boolean;
  onChange?: (checked: boolean) => void;
  className?: string;
};

export default function Checkbox({
  label,
  checked,
  defaultChecked = false,
  indeterminate = false,
  disabled = false,
  onChange,
  className = "",
}: CheckboxProps) {
  const [internal, setInternal] = useState(defaultChecked);
  const isChecked = checked ?? internal;
  const ariaChecked = indeterminate ? "mixed" : isChecked ? "true" : "false";

  const toggle = () => {
    if (disabled) return;
    const next = !isChecked;
    if (checked === undefined) setInternal(next);
    onChange?.(next);
  };

  return (
    <button
      type="button"
      role="checkbox"
      aria-checked={ariaChecked}
      disabled={disabled}
      className={`h-choice${disabled ? " h-choice--disabled" : ""}${className ? ` ${className}` : ""}`}
      onClick={toggle}
    >
      <span className="h-choice__box">
        {indeterminate ? (
          <span className="h-choice__bar" />
        ) : isChecked ? (
          <TablerIcon name="check" size={12} stroke={2.2} />
        ) : null}
      </span>
      {label !== undefined ? <span className="h-choice__label">{label}</span> : null}
    </button>
  );
}
