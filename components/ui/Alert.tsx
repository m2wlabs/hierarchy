import type { ReactNode } from "react";
import { TablerIcon, type TablerIconName } from "./Icon";

export type AlertTone = "info" | "success" | "warning" | "danger";

export type AlertProps = {
  tone?: AlertTone;
  title?: string;
  text?: string;
  icon?: TablerIconName;
  children?: ReactNode;
  className?: string;
};

export default function Alert({
  tone = "info",
  title = "Heads up",
  text = "Plan v2 is locked for this stage.",
  icon = "alert-triangle",
  children,
  className = "",
}: AlertProps) {
  return (
    <div
      className={`h-alert h-alert--${tone}${className ? ` ${className}` : ""}`}
      role={tone === "danger" || tone === "warning" ? "alert" : "status"}
    >
      <span className="h-alert__icon">
        <TablerIcon name={icon} size={16} />
      </span>
      <div className="h-alert__body">
        <p className="h-alert__title">{title}</p>
        <p className="h-alert__text">{children ?? text}</p>
      </div>
    </div>
  );
}
