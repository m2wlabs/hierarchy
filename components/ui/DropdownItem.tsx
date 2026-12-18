"use client";

import { TablerIcon, type TablerIconName } from "./Icon";

export type DropdownItemProps = {
  icon?: TablerIconName;
  label: string;
  shortcut?: string;
  disabled?: boolean;
  title?: string;
  onClick?: () => void;
  iconTone?: "default" | "warning";
  className?: string;
};

export default function DropdownItem({
  icon = "refresh",
  label = "Reassign task",
  shortcut,
  disabled = false,
  title,
  onClick,
  iconTone = "default",
  className = "",
}: DropdownItemProps) {
  return (
    <button
      type="button"
      role="menuitem"
      className={`h-dropdown-item${className ? ` ${className}` : ""}`}
      disabled={disabled}
      title={title}
      onClick={onClick}
    >
      <span
        className={`h-dropdown-item__icon${iconTone === "warning" ? " h-dropdown-item__icon--warning" : ""}`}
      >
        <TablerIcon name={icon} size={16} />
      </span>
      <span className="h-dropdown-item__label">{label}</span>
      <span className="h-dropdown-item__spacer" />
      {shortcut ? <span className="h-dropdown-item__key">{shortcut}</span> : null}
    </button>
  );
}
