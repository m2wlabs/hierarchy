import type { ReactNode } from "react";
import Avatar from "@/components/ui/Avatar";
import Button from "@/components/ui/Button";
import Search from "@/components/ui/Search";
import StatusBadge from "@/components/ui/StatusBadge";
import Switch from "@/components/ui/Switch";
import { TablerIcon, type TablerIconName } from "@/components/ui/Icon";

export function SessionPageHeading({
  eyebrow,
  icon,
  title,
  description,
  action,
}: {
  eyebrow?: string;
  icon?: TablerIconName;
  title: string;
  description?: string;
  action?: ReactNode;
}) {
  return (
    <header className="session-page-heading">
      <div className="session-page-heading__copy">
        {eyebrow ? (
          <span className="session-page-heading__eyebrow">
            {icon ? <TablerIcon name={icon} size={12} /> : null}
            {eyebrow}
          </span>
        ) : null}
        <h1>{title}</h1>
        {description ? <p>{description}</p> : null}
      </div>
      {action ? <div className="session-page-heading__action">{action}</div> : null}
    </header>
  );
}

export function SessionMetric({ label, value, meta }: { label: string; value: string | number; meta?: string }) {
  return (
    <section className="session-metric">
      <span className="session-metric__label">{label}</span>
      <strong className="session-metric__value">{value}</strong>
      {meta ? <span className="session-metric__meta">{meta}</span> : null}
    </section>
  );
}

export function SessionRecord({
  icon,
  title,
  meta,
  status,
  selected = false,
  onClick,
}: {
  icon: TablerIconName;
  title: string;
  meta: string;
  status: "pending" | "claimed" | "in-progress" | "in-review" | "approved" | "blocked";
  selected?: boolean;
  onClick?: () => void;
}) {
  return (
    <button type="button" className={`session-record${selected ? " is-selected" : ""}`} onClick={onClick}>
      <span className="session-record__icon"><TablerIcon name={icon} size={15} /></span>
      <span className="session-record__copy"><strong>{title}</strong><small>{meta}</small></span>
      <StatusBadge status={status} className="session-record__status" />
      <span className="session-record__arrow"><TablerIcon name="chevron-right" size={13} /></span>
    </button>
  );
}

export function SessionDetailHeading({
  label,
  title,
  description,
  status,
}: {
  label: string;
  title: string;
  description?: string;
  status?: "pending" | "claimed" | "in-progress" | "in-review" | "approved" | "blocked";
}) {
  return (
    <header className="session-detail-heading">
      <div className="session-detail-heading__meta"><span>{label}</span>{status ? <StatusBadge status={status} /> : null}</div>
      <h2>{title}</h2>
      {description ? <p>{description}</p> : null}
    </header>
  );
}

export function ActivityRunRow({ icon, title, detail, time }: { icon: TablerIconName; title: string; detail: string; time: string }) {
  return (
    <div className="activity-run-row">
      <TablerIcon name={icon} size={14} />
      <span className="activity-run-row__copy"><strong>{title}</strong><small>{detail}</small></span>
      <time>{time}</time>
    </div>
  );
}

export function ListToolbar({
  placeholder,
  value,
  onChange,
  filterLabel,
  onFilter,
}: {
  placeholder: string;
  value: string;
  onChange: (value: string) => void;
  filterLabel: string;
  onFilter?: () => void;
}) {
  return (
    <div className="list-toolbar">
      <Search placeholder={placeholder} value={value} onChange={onChange} shortcut="" size="lg" radius="sm" />
      <Button tone="secondary" size="compact" className="list-toolbar__filter" onClick={onFilter}>
        {filterLabel} <TablerIcon name="chevron-down" size={13} />
      </Button>
    </div>
  );
}

export function BoardTaskCard({
  id,
  title,
  agent,
  onClick,
}: {
  id: string;
  title: string;
  agent?: string | null;
  onClick?: () => void;
}) {
  const initials = (agent ?? "?").slice(0, 2).toUpperCase();
  return (
    <button type="button" className="board-task-card" onClick={onClick}>
      <span className="board-task-card__ticket"><span>{id}</span><TablerIcon name="chevron-right" size={11} /></span>
      <span className="board-task-card__title">{title}</span>
      <span className="board-task-card__assignee">
        <Avatar initials={initials} size="sm" className="board-task-card__avatar" />
        <span>{agent ?? "Unassigned"}</span>
      </span>
    </button>
  );
}

export function HookFlowRow({
  icon,
  title,
  trigger,
  checked,
  disabled,
  onChange,
}: {
  icon: TablerIconName;
  title: string;
  trigger: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <div className="hook-flow-row">
      <TablerIcon name={icon} size={14} />
      <span className="hook-flow-row__copy"><strong>{title}</strong><small>{trigger}</small></span>
      <Switch aria-label={`Toggle ${title}`} checked={checked} disabled={disabled} onChange={onChange} />
    </div>
  );
}

export function ArtifactIndexRow({
  icon,
  filename,
  meta,
  taskId,
  status,
  label,
  onClick,
}: {
  icon: TablerIconName;
  filename: string;
  meta: string;
  taskId: string;
  status: "verified" | "unverified" | "corrupt";
  label: string;
  onClick?: () => void;
}) {
  return (
    <button type="button" className="artifact-index-row" onClick={onClick}>
      <span className="artifact-index-row__tile"><TablerIcon name={icon} size={13} /></span>
      <span className="artifact-index-row__copy"><strong>{filename}</strong><small>{meta}</small></span>
      <span className="artifact-index-row__task">{taskId}</span>
      <span className={`artifact-index-row__status artifact-index-row__status--${status}`}><i />{label}</span>
    </button>
  );
}
