"use client";

import { useState } from "react";
import { TablerIcon } from "./Icon";

export type TaskRowProps = {
  title?: string;
  meta?: string;
  status?: string;
  avatar?: string;
  defaultChecked?: boolean;
  className?: string;
  onOpen?: () => void;
};

export default function TaskRow({
  title = "Wire evidence validator",
  meta = "T-142 · Worker · 2h ago",
  status = "In progress",
  avatar = "W",
  defaultChecked = false,
  className = "",
  onOpen,
}: TaskRowProps) {
  const [checked, setChecked] = useState(defaultChecked);

  const main = (
    <>
      <span className="h-task-row__title">{title}</span>
      <span className="h-task-row__meta">{meta}</span>
    </>
  );

  return (
    <div className={`h-task-row${className ? ` ${className}` : ""}`}>
      <button
        type="button"
        role="checkbox"
        aria-checked={checked}
        aria-label={checked ? `Mark "${title}" as not done` : `Mark "${title}" as done`}
        className="h-task-row__check"
        onClick={() => setChecked((value) => !value)}
      >
        {checked ? <TablerIcon name="check" size={12} stroke={2.2} /> : null}
      </button>
      {onOpen ? (
        <button
          type="button"
          className="h-task-row__main"
          onClick={onOpen}
          aria-label={`Open task ${title}`}
          style={{
            background: "none",
            border: 0,
            color: "inherit",
            font: "inherit",
            padding: 0,
            textAlign: "left",
            cursor: "pointer",
          }}
        >
          {main}
        </button>
      ) : (
        <div className="h-task-row__main">{main}</div>
      )}
      <span className="h-task-row__status">{status}</span>
      <span className="h-task-row__avatar" aria-hidden="true">
        {avatar}
      </span>
    </div>
  );
}
