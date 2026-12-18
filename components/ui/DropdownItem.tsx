"use client";

import { TablerIcon, type TablerIconName } from "./Icon";

export type DropdownItemProps = {
  icon?: TablerIconName;
  label: string;
  shortcut?: string;
  hasSubmenu?: boolean;
  disabled?: boolean;
  title?: string;
  onClick?: () => void;
  onMouseEnter?: () => void;
  iconTone?: "default" | "warning" | "danger";
  className?: string;
};

export default function DropdownItem({
  icon = "refresh",
  label = "Reassign task",
  shortcut,
  hasSubmenu = false,
  disabled = false,
  title,
  onClick,
  onMouseEnter,
  iconTone = "default",
  className = "",
}: DropdownItemProps) {
  return (
    <button
      type="button"
      role="menuitem"
      aria-haspopup={hasSubmenu ? "menu" : undefined}
      className={`h-dropdown-item${iconTone === "danger" ? " h-dropdown-item--danger" : ""}${className ? ` ${className}` : ""}`}
      disabled={disabled}
      title={title}
      onClick={onClick}
      onMouseEnter={onMouseEnter}
    >
      <span
        className={`h-dropdown-item__icon${iconTone !== "default" ? ` h-dropdown-item__icon--${iconTone}` : ""}`}
      >
        <TablerIcon name={icon} size={16} />
      </span>
      <span className="h-dropdown-item__label">{label}</span>
      <span className="h-dropdown-item__spacer" />
      {shortcut ? <span className="h-dropdown-item__key">{shortcut}</span> : null}
      {hasSubmenu ? (
        <span className="h-dropdown-item__submenu-chev">
          <TablerIcon name="chevron-right" size={14} />
        </span>
      ) : null}
    </button>
  );
}
