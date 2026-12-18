"use client";

import { useState, type ReactNode } from "react";
import { TablerIcon, type TablerIconName } from "@/components/ui/Icon";
import SettingsSubitem from "./SettingsSubitem";

export type SettingsSectionProps = {
  label?: string;
  icon?: TablerIconName;
  count?: number | string;
  subitems?: string[];
  defaultExpanded?: boolean;
  expanded?: boolean;
  onToggle?: (expanded: boolean) => void;
  activeSubitem?: number;
  onSelectSubitem?: (index: number) => void;
  children?: ReactNode;
  className?: string;
};

export default function SettingsSection({
  label = "Section",
  icon = "folder",
  count,
  subitems,
  defaultExpanded = false,
  expanded,
  onToggle,
  activeSubitem = 0,
  onSelectSubitem,
  children,
  className = "",
}: SettingsSectionProps) {
  const [internal, setInternal] = useState(defaultExpanded);
  const open = expanded ?? internal;

  const handleToggle = () => {
    const next = !open;
    if (expanded === undefined) setInternal(next);
    onToggle?.(next);
  };

  return (
    <div
      className={`h-settings-section${open ? " h-settings-section--expanded" : ""}${className ? ` ${className}` : ""}`}
    >
      <button
        type="button"
        className="h-settings-section__heading"
        aria-expanded={open}
        onClick={handleToggle}
      >
        <span className="h-settings-section__icon">
          <TablerIcon name={icon} size={14} />
        </span>
        <span className="h-settings-section__label">{label}</span>
        {count !== undefined && count !== "" ? (
          <span className="h-settings-section__count">{count}</span>
        ) : null}
        <span className="h-settings-section__disclosure">
          <TablerIcon name="chevron-right" size={14} />
        </span>
      </button>
      <div
        className="h-settings-section__subitems"
        aria-hidden={!open}
        inert={open ? undefined : true}
      >
        <div className="h-settings-section__subitems-inner">
          <div className="h-settings-subitems">
            {(subitems ?? []).map((item, index) => (
              <SettingsSubitem
                key={`${index}-${item}`}
                label={item}
                selected={activeSubitem === index}
                onClick={() => onSelectSubitem?.(index)}
              />
            ))}
            {children}
          </div>
        </div>
      </div>
    </div>
  );
}
