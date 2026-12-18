import IconButton from "@/components/ui/IconButton";
import Button from "@/components/ui/Button";
import { SidebarSimpleGlyph, TablerIcon } from "@/components/ui/Icon";

export default function SessionBar({
  project,
  session,
  sidebarOpen = true,
  onToggleSidebar,
  onSearch,
  onPause,
  paused = false,
}: {
  project: string;
  session: string;
  sidebarOpen?: boolean;
  onToggleSidebar?: () => void;
  onSearch?: () => void;
  onPause?: () => void;
  paused?: boolean;
}) {
  const toggleLabel = sidebarOpen ? "Collapse session sidebar" : "Expand session sidebar";
  return (
    <header className="session-bar">
      <div className="session-bar__identity">
        {onToggleSidebar ? (
          <button
            type="button"
            className={`session-bar__toggle${sidebarOpen ? " is-active" : ""}`}
            aria-label={toggleLabel}
            title={toggleLabel}
            aria-pressed={sidebarOpen}
            onClick={onToggleSidebar}
          >
            <SidebarSimpleGlyph filled={sidebarOpen} size={16} />
          </button>
        ) : null}
        <TablerIcon name="folder" size={15} className="session-bar__folder" />
        <span className="session-bar__project">{project}</span>
        <TablerIcon name="chevron-right" size={12} className="session-bar__chevron" />
        <strong className="session-bar__session">{session}</strong>
      </div>
      <div className="session-bar__actions">
        <IconButton icon="search" label="Search session" size={24} iconSize={15} onClick={onSearch} />
        {onPause ? <Button tone="secondary" size="compact" onClick={onPause}>{paused ? "Resume agents" : "Pause agents"}</Button> : null}
      </div>
    </header>
  );
}
