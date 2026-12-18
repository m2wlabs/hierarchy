"use client";

import { useRef, useState } from "react";

export type TabOption =
  | string
  | {
      label: string;
      count?: number;
      disabled?: boolean;
    };

export type TabsProps = {
  items?: TabOption[];
  value?: number;
  defaultIndex?: number;
  onChange?: (index: number) => void;
  ariaLabel?: string;
  className?: string;
  size?: "sm" | "md";
};

function normalizeTab(item: TabOption): { label: string; count?: number; disabled?: boolean } {
  return typeof item === "string" ? { label: item } : item;
}

export default function Tabs({
  items = [],
  value,
  defaultIndex = 0,
  onChange,
  ariaLabel = "Tabs",
  className = "",
  size = "md",
}: TabsProps) {
  const [internal, setInternal] = useState(defaultIndex);
  const tabRefs = useRef<(HTMLButtonElement | null)[]>([]);
  const current = value ?? internal;

  const selectIndex = (index: number) => {
    if (value === undefined) setInternal(index);
    onChange?.(index);
  };

  const normalized = items.map(normalizeTab);

  const moveFocus = (from: number, step: number) => {
    if (normalized.length === 0) return;
    for (let offset = 1; offset <= normalized.length; offset += 1) {
      const next = (from + step * offset + normalized.length) % normalized.length;
      if (!normalized[next].disabled) {
        selectIndex(next);
        tabRefs.current[next]?.focus();
        return;
      }
    }
  };

  return (
    <div
      className={`h-tabs h-tabs--${size}${className ? ` ${className}` : ""}`}
      role="tablist"
      aria-label={ariaLabel}
    >
      {normalized.map((item, index) => {
        const isActive = index === current;
        return (
          <button
            key={`${index}-${item.label}`}
            ref={(el) => {
              tabRefs.current[index] = el;
            }}
            type="button"
            role="tab"
            tabIndex={isActive ? 0 : -1}
            aria-selected={isActive}
            disabled={item.disabled}
            className={`h-tabs__tab${isActive ? " is-active" : ""}`}
            onClick={() => selectIndex(index)}
            onKeyDown={(event) => {
              if (event.key === "ArrowRight") {
                event.preventDefault();
                moveFocus(index, 1);
              } else if (event.key === "ArrowLeft") {
                event.preventDefault();
                moveFocus(index, -1);
              } else if (event.key === "Home") {
                event.preventDefault();
                const first = normalized.findIndex((option) => !option.disabled);
                if (first >= 0) {
                  selectIndex(first);
                  tabRefs.current[first]?.focus();
                }
              } else if (event.key === "End") {
                event.preventDefault();
                for (let i = normalized.length - 1; i >= 0; i -= 1) {
                  if (!normalized[i].disabled) {
                    selectIndex(i);
                    tabRefs.current[i]?.focus();
                    break;
                  }
                }
              }
            }}
          >
            <span className="h-tabs__label">{item.label}</span>
            {item.count !== undefined ? (
              <span className="h-tabs__count">{item.count}</span>
            ) : null}
          </button>
        );
      })}
    </div>
  );
}
