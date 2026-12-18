import { TablerIcon, type TablerIconName } from "./Icon";

export type ReviewFileRowProps = {
  icon: TablerIconName;
  iconTone?: "muted" | "info" | "warning" | "danger";
  fileName: string;
  directory: string;
  additions?: number;
  deletions?: number;
  expanded?: boolean;
  onClick?: () => void;
};

export default function ReviewFileRow({
  icon,
  iconTone = "muted",
  fileName,
  directory,
  additions,
  deletions,
  expanded = false,
  onClick,
}: ReviewFileRowProps) {
  return (
    <button
      type="button"
      className="h-review-file-row"
      aria-expanded={expanded}
      onClick={onClick}
    >
      <TablerIcon name={icon} size={14} className={`h-review-file-row__icon h-review-file-row__icon--${iconTone}`} />
      <span className="h-review-file-row__name">{fileName}</span>
      <span className="h-review-file-row__directory">{directory}</span>
      <span className="h-review-file-row__spacer" />
      {additions !== undefined ? <span className="h-review-file-row__add">+{additions}</span> : null}
      {deletions !== undefined ? <span className="h-review-file-row__del">-{deletions}</span> : null}
      <TablerIcon name={expanded ? "chevron-down" : "chevron-right"} size={13} className="h-review-file-row__chevron" />
    </button>
  );
}
