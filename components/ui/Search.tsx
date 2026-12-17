"use client";

import { useState } from "react";
import { TablerIcon } from "./Icon";

export type SearchProps = {
  placeholder?: string;
  value?: string;
  defaultValue?: string;
  onChange?: (value: string) => void;
  shortcut?: string;
  variant?: "default" | "flat";
  className?: string;
  autoFocus?: boolean;
};

export default function Search({
  placeholder = "Search tasks, agents or evidence",
  value,
  defaultValue = "",
  onChange,
  shortcut = "⌘K",
  variant = "default",
  className = "",
  autoFocus = false,
}: SearchProps) {
  const [internal, setInternal] = useState(defaultValue);
  const current = value ?? internal;

  return (
    <div
      className={`h-search${variant === "flat" ? " h-search--flat" : ""}${className ? ` ${className}` : ""}`}
    >
      <TablerIcon name="search" size={16} className="h-search__icon" />
      <input
        className="h-search__input"
        type="text"
        value={current}
        placeholder={placeholder}
        aria-label={placeholder}
        autoFocus={autoFocus}
        spellCheck={false}
        onChange={(event) => {
          const next = event.target.value;
          if (value === undefined) setInternal(next);
          onChange?.(next);
        }}
      />
      {shortcut ? <span className="h-search__kbd">{shortcut}</span> : null}
    </div>
  );
}
