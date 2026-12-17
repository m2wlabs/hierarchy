import type { ReactNode } from "react";

export type AvatarSize = "sm" | "md" | "lg";

export type AvatarProps = {
  initials?: ReactNode;
  size?: AvatarSize;
  className?: string;
  title?: string;
};

export default function Avatar({
  initials = "TD",
  size = "md",
  className = "",
  title,
}: AvatarProps) {
  return (
    <span
      className={`h-avatar h-avatar--${size}${className ? ` ${className}` : ""}`}
      title={title}
      aria-hidden={title ? undefined : "true"}
    >
      {initials}
    </span>
  );
}
