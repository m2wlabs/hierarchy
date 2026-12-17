import type { ReactNode } from "react";

export type TagTone = "neutral" | "sun" | "success" | "danger";

export type TagProps = {
  tone?: TagTone;
  children?: ReactNode;
  className?: string;
};

export default function Tag({ tone = "neutral", children = "design-system", className = "" }: TagProps) {
  return (
    <span className={`h-tag h-tag--${tone}${className ? ` ${className}` : ""}`}>{children}</span>
  );
}
