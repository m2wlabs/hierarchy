"use client";

import { useState } from "react";

export type TabsProps = {
  items?: string[];
  value?: number;
  defaultIndex?: number;
  onChange?: (index: number) => void;
  ariaLabel?: string;
  className?: string;
};

const DEFAULT_TABS = ["Tab 1", "Tab 2", "Tab 3", "Tab 4", "Tab 5", "Tab 6"];

export default function Tabs({
  items = DEFAULT_TABS,
  value,
  defaultIndex = 0,
  onChange,
  ariaLabel = "Tabs",
  className = "",
}: TabsProps) {
  const [internal, setInternal] = useState(defaultIndex);
  const current = value ?? internal;

  return (
    <div
      className={`h-tabs${className ? ` ${className}` : ""}`}
      role="tablist"
      aria-label={ariaLabel}
    >
      {items.map((label, index) => {
        const isActive = index === current;
        return (
          <button
            key={`${index}-${label}`}
            type="button"
            role="tab"
            aria-selected={isActive}
            className={`h-tabs__tab${isActive ? " is-active" : ""}`}
            onClick={() => {
              if (value === undefined) setInternal(index);
              onChange?.(index);
            }}
          >
            {label}
          </button>
        );
      })}
    </div>
  );
}
