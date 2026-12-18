import { Fragment } from "react";
import { TablerIcon } from "./Icon";

export type BreadcrumbProps = {
  items?: string[];
  className?: string;
  size?: "sm" | "md";
};

export default function Breadcrumb({
  items = [],
  className = "",
  size = "md",
}: BreadcrumbProps) {
  return (
    <nav aria-label="Breadcrumb" className={`h-breadcrumb h-breadcrumb--${size}${className ? ` ${className}` : ""}`}>
      {items.map((item, index) => {
        const isCurrent = index === items.length - 1;
        return (
          <Fragment key={`${index}-${item}`}>
            {index > 0 ? (
              <span className="h-breadcrumb__sep" aria-hidden="true">
                <TablerIcon name="chevron-right" size={12} />
              </span>
            ) : null}
            <span
              className={`h-breadcrumb__item${isCurrent ? " h-breadcrumb__item--current" : ""}`}
              aria-current={isCurrent ? "page" : undefined}
            >
              {item}
            </span>
          </Fragment>
        );
      })}
    </nav>
  );
}
