"use client";

import DropdownItem from "./DropdownItem";
import type { TablerIconName } from "./Icon";

export type ProjectMenuAction = "pin" | "copy" | "settings" | "explorer" | "delete";

export type ProjectMenuProps = {
  onAction?: (action: ProjectMenuAction) => void;
  className?: string;
};

const PROJECT_MENU_ITEMS: {
  id: ProjectMenuAction;
  icon: TablerIconName;
  label: string;
  iconTone?: "default" | "warning";
}[] = [
  { id: "pin", icon: "pin", label: "Pin Project" },
  { id: "copy", icon: "copy", label: "Copy Project Name" },
  { id: "settings", icon: "settings", label: "Project Settings" },
  { id: "explorer", icon: "folder", label: "Show in File Explorer", iconTone: "warning" },
  { id: "delete", icon: "trash", label: "Delete Project" },
];

export default function ProjectMenu({ onAction, className = "" }: ProjectMenuProps) {
  return (
    <div
      className={`project-menu${className ? ` ${className}` : ""}`}
      role="menu"
      aria-label="Project actions"
    >
      {PROJECT_MENU_ITEMS.map((item) => (
        <DropdownItem
          key={item.id}
          icon={item.icon}
          label={item.label}
          iconTone={item.iconTone}
          onClick={() => onAction?.(item.id)}
        />
      ))}
    </div>
  );
}
