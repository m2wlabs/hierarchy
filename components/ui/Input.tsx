"use client";

import { useId, type InputHTMLAttributes } from "react";

export type InputProps = Omit<InputHTMLAttributes<HTMLInputElement>, "size"> & {
  label?: string;
  hint?: string;
  error?: boolean;
  containerClassName?: string;
};

export default function Input({
  label = "Task title",
  hint = "Required · 120 characters",
  placeholder = "Describe the work",
  error = false,
  disabled = false,
  id,
  className = "",
  containerClassName = "",
  ...rest
}: InputProps) {
  const autoId = useId();
  const inputId = id ?? autoId;

  return (
    <div
      className={`h-input${error ? " h-input--error" : ""}${disabled ? " h-input--disabled" : ""}${containerClassName ? ` ${containerClassName}` : ""}`}
    >
      {label ? (
        <label className="h-input__label" htmlFor={inputId}>
          {label}
        </label>
      ) : null}
      <div className="h-input__field">
        <input
          id={inputId}
          className={`h-input__control${className ? ` ${className}` : ""}`}
          placeholder={placeholder}
          disabled={disabled}
          aria-invalid={error || undefined}
          {...rest}
        />
      </div>
      {hint ? <span className="h-input__hint">{hint}</span> : null}
    </div>
  );
}
