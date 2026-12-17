"use client";

import Switch from "@/components/ui/Switch";
import { TablerIcon } from "@/components/ui/Icon";
import type { SettingsRow } from "./settingsData";

export function SettingsToggleRow({
  title,
  description,
  defaultOn = false,
  variant = "line",
}: {
  title: string;
  description: string;
  defaultOn?: boolean;
  variant?: "line" | "card";
}) {
  return (
    <div className={`s-row ${variant === "card" ? "s-row--card" : "s-row--line"}`}>
      <div className="s-row__copy">
        <span className="s-row__title">{title}</span>
        <span className="s-row__desc">{description}</span>
      </div>
      <Switch defaultChecked={defaultOn} aria-label={title} />
    </div>
  );
}

export function SettingsSelectRow({
  title,
  description,
  value,
}: {
  title: string;
  description: string;
  value: string;
}) {
  return (
    <div className="s-row s-row--line">
      <div className="s-row__copy">
        <span className="s-row__title">{title}</span>
        <span className="s-row__desc">{description}</span>
      </div>
      <button
        type="button"
        className="s-select-row"
        aria-label={`${title}: ${value}`}
        title={title}
      >
        <span className="s-select-row__value">{value}</span>
        <span className="s-select-row__chevron" aria-hidden="true">
          <TablerIcon name="chevron-down" size={14} />
        </span>
      </button>
    </div>
  );
}

export function SettingsInputRow({
  title,
  description,
  value,
}: {
  title: string;
  description: string;
  value: string;
}) {
  return (
    <div className="s-row s-row--line">
      <div className="s-row__copy">
        <span className="s-row__title">{title}</span>
        <span className="s-row__desc">{description}</span>
      </div>
      <span className="s-input-row" title={value}>
        {value}
      </span>
    </div>
  );
}

export function SettingsActionRow({
  title,
  description,
  actionLabel,
}: {
  title: string;
  description: string;
  actionLabel: string;
}) {
  return (
    <div className="s-row s-row--card">
      <div className="s-row__copy">
        <span className="s-row__title">{title}</span>
        <span className="s-row__desc">{description}</span>
      </div>
      <button type="button" className="s-action">
        {actionLabel}
      </button>
    </div>
  );
}

export function SettingsDangerRow({
  title,
  description,
  actionLabel,
}: {
  title: string;
  description: string;
  actionLabel: string;
}) {
  return (
    <div className="s-row s-row--card">
      <div className="s-row__copy">
        <span className="s-row__title">{title}</span>
        <span className="s-row__desc">{description}</span>
      </div>
      <button type="button" className="s-action s-action--danger">
        {actionLabel}
      </button>
    </div>
  );
}

export function SettingsListRow({
  title,
  description,
  value,
}: {
  title: string;
  description: string;
  value: string;
}) {
  return (
    <div className="s-row s-row--card">
      <div className="s-row__copy">
        <span className="s-row__title">{title}</span>
        <span className="s-row__desc">{description}</span>
      </div>
      <span className="s-row__value">{value}</span>
    </div>
  );
}

export function SettingsKeyRow({
  title,
  description,
  shortcut,
}: {
  title: string;
  description: string;
  shortcut: string;
}) {
  return (
    <div className="s-row s-row--card">
      <div className="s-row__copy">
        <span className="s-row__title">{title}</span>
        <span className="s-row__desc">{description}</span>
      </div>
      <kbd className="s-key">{shortcut}</kbd>
    </div>
  );
}

export function SettingsAccountRow({
  title,
  description,
  connected,
  actionLabel,
}: {
  title: string;
  description: string;
  connected: boolean;
  actionLabel: string;
}) {
  return (
    <div className="s-row s-row--card">
      <div className="s-row__copy">
        <span className="s-row__title">{title}</span>
        <span className="s-row__desc">{description}</span>
      </div>
      <div className="s-row__right">
        <span className={`s-status-pill${connected ? " s-status-pill--connected" : ""}`}>
          {connected ? "Connected" : "Not connected"}
        </span>
        <button type="button" className="s-account-action">
          {actionLabel}
        </button>
      </div>
    </div>
  );
}

export function SettingsVersionRow({
  title,
  meta,
  tag,
}: {
  title: string;
  meta: string;
  tag: string;
}) {
  return (
    <div className="s-version">
      <span className="s-version__mark" aria-hidden="true">
        <TablerIcon name="stack-2" size={18} />
      </span>
      <div className="s-version__copy">
        <span className="s-version__title">{title}</span>
        <span className="s-version__meta">{meta}</span>
      </div>
      <span className="s-version__tag">{tag}</span>
    </div>
  );
}

export function SettingsRowView({ row }: { row: SettingsRow }) {
  switch (row.kind) {
    case "toggle":
      return (
        <SettingsToggleRow
          title={row.title}
          description={row.description}
          defaultOn={row.defaultOn}
          variant={row.variant}
        />
      );
    case "select":
      return <SettingsSelectRow title={row.title} description={row.description} value={row.value} />;
    case "input":
      return <SettingsInputRow title={row.title} description={row.description} value={row.value} />;
    case "action":
      return (
        <SettingsActionRow
          title={row.title}
          description={row.description}
          actionLabel={row.actionLabel}
        />
      );
    case "danger":
      return (
        <SettingsDangerRow
          title={row.title}
          description={row.description}
          actionLabel={row.actionLabel}
        />
      );
    case "list":
      return <SettingsListRow title={row.title} description={row.description} value={row.value} />;
    case "key":
      return (
        <SettingsKeyRow title={row.title} description={row.description} shortcut={row.shortcut} />
      );
    case "account":
      return (
        <SettingsAccountRow
          title={row.title}
          description={row.description}
          connected={row.connected}
          actionLabel={row.actionLabel}
        />
      );
    case "version":
      return <SettingsVersionRow title={row.title} meta={row.meta} tag={row.tag} />;
    default:
      return null;
  }
}
