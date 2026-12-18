import type { ReactNode } from "react";
import { TablerIcon, type TablerIconName } from "./Icon";

export type EmptyStateProps = {
  icon?: TablerIconName;
  title?: string;
  text?: string;
  action?: ReactNode;
  children?: ReactNode;
  className?: string;
};

export default function EmptyState({
  icon = "inbox",
  title = "No evidence yet",
  text = "Attach a screenshot, log or test run to unlock review.",
  action,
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
      {action ? <div className="h-empty__action">{action}</div> : null}
    </div>
  );
}
