import type { ReactNode } from "react";

export type StatusBadgeTone =
  | "claimed"
  | "in-progress"
  | "in-review"
  | "approved"
  | "blocked"
  | "pending";

const DEFAULT_LABELS: Record<StatusBadgeTone, string> = {
  claimed: "Claimed",
  "in-progress": "In progress",
  "in-review": "In review",
  approved: "Approved",
  blocked: "Blocked",
  pending: "Pending",
};

export type StatusBadgeProps = {
  status?: StatusBadgeTone;
  children?: ReactNode;
  className?: string;
};

export default function StatusBadge({
  status = "in-progress",
  children,
  className = "",
}: StatusBadgeProps) {
  return (
    <span
      className={`h-status-badge h-status-badge--${status}${className ? ` ${className}` : ""}`}
      data-status={status}
    >
      {children ?? DEFAULT_LABELS[status]}
    </span>
  );
}
