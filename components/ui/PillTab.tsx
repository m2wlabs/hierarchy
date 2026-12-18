"use client";

import type { MouseEvent } from "react";
import { TablerIcon, type TablerIconName } from "./Icon";

export type PillTabProps = {
  icon: TablerIconName;
  label: string;
  active?: boolean;
  onSelect?: () => void;
  onClose?: () => void;
  closable?: boolean;
};

export default function PillTab({
  icon,
  label,
  active = false,
  onSelect,
  onClose,
  closable = false,
}: PillTabProps) {
  const close = (event: MouseEvent<HTMLButtonElement>) => {
    event.stopPropagation();
    onClose?.();
  };

  return (
    <span className={`h-pill-tab${active ? " is-active" : ""}`}>
      <button
        type="button"
        className="h-pill-tab__select"
        aria-selected={active}
        role="tab"
        onClick={onSelect}
      >
        <TablerIcon name={icon} size={13} className="h-pill-tab__icon" />
        <span className="h-pill-tab__label">{label}</span>
      </button>
      {closable ? (
        <button
          type="button"
          className="h-pill-tab__close"
          aria-label={`Close ${label}`}
          title={`Close ${label}`}
          onClick={close}
        >
          <TablerIcon name="x" size={12} />
        </button>
      ) : null}
    </span>
  );
}
