"use client";

import { useEffect, useId, useRef, useState } from "react";
import { TablerIcon } from "./Icon";

export type SelectProps = {
  label?: string;
  options?: string[];
  value?: string;
  defaultValue?: string;
  onChange?: (value: string) => void;
  disabled?: boolean;
  className?: string;
  size?: "xs" | "sm" | "md";
};

export default function Select({
  label,
  options = [],
  value,
  defaultValue,
  onChange,
  disabled = false,
  className = "",
  size = "md",
}: SelectProps) {
  const [internal, setInternal] = useState(defaultValue ?? options[0] ?? "");
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const labelId = useId();
  const selected = value ?? internal;

  useEffect(() => {
    if (!open) return;

    const onPointerDown = (event: PointerEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) setOpen(false);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };

    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  const choose = (option: string) => {
    if (value === undefined) setInternal(option);
    onChange?.(option);
    setOpen(false);
  };

  return (
    <div
      ref={rootRef}
      className={`h-select h-select--${size}${disabled ? " h-select--disabled" : ""}${className ? ` ${className}` : ""}`}
    >
      {label ? (
        <span className="h-select__label" id={labelId}>
          {label}
        </span>
      ) : null}
      <button
        type="button"
        className="h-select__control"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-labelledby={label ? labelId : undefined}
        disabled={disabled}
        onClick={() => setOpen((current) => !current)}
      >
        <span className="h-select__value">{selected}</span>
        <span className="h-select__chevron">
          <TablerIcon name={open ? "chevron-up" : "chevron-down"} size={14} />
        </span>
      </button>
      {open ? (
        <div className="h-select__menu" role="listbox" aria-labelledby={label ? labelId : undefined}>
          {options.map((option) => {
            const isSelected = option === selected;
            return (
              <button
                key={option}
                type="button"
                role="option"
                aria-selected={isSelected}
                className={`h-select__option${isSelected ? " is-selected" : ""}`}
                onClick={() => choose(option)}
              >
                <span>{option}</span>
                {isSelected ? (
                  <span className="h-select__check">
                    <TablerIcon name="check" size={14} />
                  </span>
                ) : null}
              </button>
            );
          })}
        </div>
      ) : null}
    </div>
  );
}
