import type { ReactNode } from "react";

export type TooltipProps = {
  children?: ReactNode;
  className?: string;
};

export default function Tooltip({
  children = "Runs in an isolated worktree",
  className = "",
}: TooltipProps) {
  return (
    <span role="tooltip" className={`h-tooltip${className ? ` ${className}` : ""}`}>
      {children}
    </span>
  );
}
