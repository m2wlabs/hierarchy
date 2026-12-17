import type { ReactNode } from "react";
import { TablerIcon, type TablerIconName } from "./Icon";

export type EmptyStateProps = {
  icon?: TablerIconName;
  title?: string;
  text?: string;
  children?: ReactNode;
  className?: string;
};

export default function EmptyState({
  icon = "inbox",
  title = "No evidence yet",
  text = "Attach a screenshot, log or test run to unlock review.",
  children,
  className = "",
}: EmptyStateProps) {
  return (
    <div className={`h-empty${className ? ` ${className}` : ""}`}>
      <span className="h-empty__icon">
        <TablerIcon name={icon} size={24} />
      </span>
      <p className="h-empty__title">{title}</p>
      <p className="h-empty__text">{children ?? text}</p>
    </div>
  );
}
