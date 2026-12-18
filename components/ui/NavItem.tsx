"use client";

import Link from "next/link";
import { TablerIcon, type TablerIconName } from "./Icon";

export type NavItemProps = {
  icon: TablerIconName;
  label: string;
  count?: number | string;
  active?: boolean;
  disabled?: boolean;
  showDisclosure?: boolean;
  hideIcon?: boolean;
  href?: string;
  onClick?: () => void;
  className?: string;
  title?: string;
};

export default function NavItem({
  icon,
  label,
  count,
  active = false,
  disabled = false,
  showDisclosure = false,
  hideIcon = false,
  href,
  onClick,
  className = "",
  title,
}: NavItemProps) {
  const classes = `h-nav-item${active ? " is-active" : ""}${className ? ` ${className}` : ""}`;
  const content = (
    <>
      {hideIcon ? null : (
        <span className="h-nav-item__icon">
          <TablerIcon name={icon} size={14} />
        </span>
      )}
      <span className="h-nav-item__label">{label}</span>
      <span className="h-nav-item__spacer" />
      {count !== undefined && count !== "" ? (
        <span className="h-nav-item__count">{count}</span>
      ) : null}
      {showDisclosure ? (
        <span className="h-nav-item__disclosure">
          <TablerIcon name="chevron-right" size={14} />
        </span>
      ) : null}
    </>
  );

  if (href && !disabled) {
    return (
      <Link
        href={href}
        className={classes}
        aria-current={active ? "page" : undefined}
        onClick={onClick}
        title={title}
      >
        {content}
      </Link>
    );
  }

  return (
    <button
      type="button"
      className={classes}
      disabled={disabled}
      aria-current={active ? "page" : undefined}
      onClick={onClick}
      title={title}
    >
      {content}
    </button>
  );
}
