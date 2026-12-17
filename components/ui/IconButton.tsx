"use client";

import type { ButtonHTMLAttributes } from "react";
import { TablerIcon, type TablerIconName } from "./Icon";

export type IconButtonTone = "ghost" | "solid" | "danger";

export type IconButtonProps = Omit<ButtonHTMLAttributes<HTMLButtonElement>, "children"> & {
  icon: TablerIconName;
  /** Accessible name, also used as the hover title. */
  label: string;
  tone?: IconButtonTone;
  size?: number;
  iconSize?: number;
  radius?: "sm" | "pill";
};

export default function IconButton({
  icon,
  label,
  tone = "ghost",
  size = 32,
  iconSize = 16,
  radius = "sm",
  type = "button",
  className = "",
  style,
  ...rest
}: IconButtonProps) {
  return (
    <button
      type={type}
      aria-label={label}
      title={label}
      className={`h-icon-btn h-icon-btn--${tone}${radius === "pill" ? " h-icon-btn--pill" : ""}${className ? ` ${className}` : ""}`}
      style={{ width: size, height: size, ...style }}
      {...rest}
    >
      <TablerIcon name={icon} size={iconSize} />
    </button>
  );
}
