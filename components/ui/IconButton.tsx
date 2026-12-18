"use client";

import type { ButtonHTMLAttributes } from "react";
import { TablerIcon, type TablerIconName } from "./Icon";

export type IconButtonTone = "ghost" | "solid" | "danger";

export type IconButtonProps = Omit<ButtonHTMLAttributes<HTMLButtonElement>, "children"> & {
  icon: TablerIconName;
  /** Accessible name, also used as the hover title. */
  label: string;
  tone?: IconButtonTone;
  size?: 22 | 24 | 26 | 28 | 30 | 32 | 35;
  iconSize?: number;
  radius?: "sm" | "pill" | "card";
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
  ...rest
}: IconButtonProps) {
  return (
    <button
      type={type}
      aria-label={label}
      title={label}
      className={`h-icon-btn h-icon-btn--${tone} h-icon-btn--size-${size}${radius !== "sm" ? ` h-icon-btn--${radius}` : ""}${className ? ` ${className}` : ""}`}
      {...rest}
    >
      <TablerIcon name={icon} size={iconSize} />
    </button>
  );
}
