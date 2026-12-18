import IconButton from "@/components/ui/IconButton";
import Button from "@/components/ui/Button";
import { TablerIcon } from "@/components/ui/Icon";

export default function SessionBar({
  project,
  session,
  onSearch,
  onPause,
  paused = false,
}: {
  project: string;
  session: string;
  onSearch?: () => void;
  onPause?: () => void;
  paused?: boolean;
}) {
  return (
    <header className="session-bar">
      <div className="session-bar__identity">
        <TablerIcon name="folder" size={15} />
        <span>{project}</span>
        <TablerIcon name="chevron-right" size={12} />
        <strong>{session}</strong>
      </div>
      <div className="session-bar__actions">
        <IconButton icon="search" label="Search session" size={24} iconSize={15} onClick={onSearch} />
        {onPause ? <Button tone="secondary" size="compact" onClick={onPause}>{paused ? "Resume agents" : "Pause agents"}</Button> : null}
      </div>
    </header>
  );
}
