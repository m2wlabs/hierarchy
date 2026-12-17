import { TablerIcon, type TablerIconName } from "./Icon";

export type AttachmentProps = {
  name?: string;
  meta?: string;
  tag?: string;
  icon?: TablerIconName;
  className?: string;
};

export default function Attachment({
  name = "evidence-142.png",
  meta = "PNG · 1.2 MB · checksum 9f2a",
  tag = "verified",
  icon = "file-text",
  className = "",
}: AttachmentProps) {
  return (
    <div className={`h-attachment${className ? ` ${className}` : ""}`}>
      <span className="h-attachment__icon">
        <TablerIcon name={icon} size={14} />
      </span>
      <span className="h-attachment__meta">
        <span className="h-attachment__name">{name}</span>
        <span className="h-attachment__sub">{meta}</span>
      </span>
      {tag ? <span className="h-attachment__tag">{tag}</span> : null}
    </div>
  );
}
