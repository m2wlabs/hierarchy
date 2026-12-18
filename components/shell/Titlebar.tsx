"use client";

import Link from "next/link";
import IconButton from "@/components/ui/IconButton";
import Logo from "@/components/ui/Logo";
import PillTab from "@/components/ui/PillTab";
import { SidebarSimpleGlyph, type TablerIconName } from "@/components/ui/Icon";
import WindowControls from "./WindowControls";

export type RightTabId = "review" | "open-file" | "terminal" | "browser" | "side-question" | "plugins";
export type RightTab = { id: RightTabId; label: string; icon: TablerIconName };
export type TitlebarStagePhase = { stage: string; phase: string };
export type TitlebarProps = {
  leftOpen?: boolean;
  rightOpen?: boolean;
  rightFullscreen?: boolean;
  onToggleLeft?: () => void;
  onToggleRight?: () => void;
  onToggleRightFullscreen?: () => void;
  leftLabel?: string;
  rightLabel?: string;
  stagePhase?: TitlebarStagePhase | null;
  tabs?: RightTab[];
  activeTabId?: RightTabId | null;
  showLauncher?: boolean;
  onSelectTab?: (id: RightTabId) => void;
  onCloseTab?: (id: RightTabId) => void;
  onShowLauncher?: () => void;
};

export default function Titlebar({
  leftOpen = true,
  rightOpen = true,
  rightFullscreen = false,
  onToggleLeft,
  onToggleRight,
  onToggleRightFullscreen,
  leftLabel = "Toggle left sidebar",
  rightLabel = "Toggle right pane",
  stagePhase = null,
  tabs = [],
  activeTabId = null,
  showLauncher = true,
  onSelectTab,
  onCloseTab,
  onShowLauncher,
}: TitlebarProps) {
  const isFullscreen = rightOpen && rightFullscreen;
  const paneOpen = rightOpen && (!showLauncher || tabs.length > 0);
  const launcherOnly = rightOpen && showLauncher && tabs.length === 0;
  const hasTabs = tabs.length > 0;
  return (
    <header
      className="titlebar"
      data-tauri-drag-region
      data-left-open={leftOpen}
      data-right-open={rightOpen}
      data-right-fullscreen={isFullscreen}
      data-pane-open={paneOpen}
      data-launcher={launcherOnly}
    >
      <div className="titlebar__left" data-tauri-drag-region>
        <Link href="/brand" className="titlebar__brand" aria-label="Hierarchy — brand guidelines" title="Brand guidelines">
          <Logo width={20} height={23} className="titlebar__mark" />
          <span className="titlebar__app">Hierarchy</span>
        </Link>
        <button
          type="button"
          className={`titlebar__toggle${leftOpen ? " is-active" : ""}`}
          aria-label={leftLabel}
          title={leftLabel}
          aria-pressed={leftOpen}
          onClick={onToggleLeft}
        >
          <SidebarSimpleGlyph filled={leftOpen} size={18} />
        </button>
      </div>
      {stagePhase && !isFullscreen ? (
        <div className="titlebar__stage" aria-label={`Stage ${stagePhase.stage} ${stagePhase.phase}`}>
          <span className="titlebar__stage-name">{stagePhase.stage}</span>
          <span className="titlebar__stage-phase">{stagePhase.phase}</span>
        </div>
      ) : null}
      <div className="titlebar__right" aria-hidden={!rightOpen} data-tauri-drag-region>
        <div className="titlebar__right-inner" data-tauri-drag-region>
          <div className="titlebar__tab-strip" data-tauri-drag-region>
            {hasTabs ? (
              <>
                <div
                  className="titlebar__tabs"
                  role="tablist"
                  aria-label="Right pane tabs"
                  onWheel={(event) => {
                    if (Math.abs(event.deltaY) > Math.abs(event.deltaX)) {
                      event.currentTarget.scrollLeft += event.deltaY;
                    }
                  }}
                >
                  {tabs.map((tab) => (
                    <PillTab
                      key={tab.id}
                      icon={tab.icon}
                      label={tab.label}
                      active={activeTabId === tab.id && !showLauncher}
                      closable
                      onSelect={() => onSelectTab?.(tab.id)}
                      onClose={() => onCloseTab?.(tab.id)}
                    />
                  ))}
                </div>
                <IconButton
                  icon="plus"
                  label="Open right pane launcher"
                  size={22}
                  iconSize={14}
                  radius="pill"
                  tabIndex={rightOpen ? 0 : -1}
                  className={`titlebar__launcher-btn${showLauncher && rightOpen ? " is-active" : ""}`}
                  onClick={onShowLauncher}
                />
              </>
            ) : null}
          </div>
          <div className="titlebar__right-actions">
            <IconButton
              icon={isFullscreen ? "minimize" : "maximize"}
              label={isFullscreen ? "Restore right pane size" : "Expand right pane fullscreen"}
              size={24}
              iconSize={15}
              tabIndex={rightOpen ? 0 : -1}
              className={`titlebar__expand-btn${isFullscreen ? " is-active" : ""}`}
              aria-pressed={isFullscreen}
              onClick={onToggleRightFullscreen}
            />
          </div>
        </div>
      </div>
      <div className="titlebar__chrome">
        <button
          type="button"
          className={`titlebar__toggle titlebar__toggle--flipped${rightOpen ? " is-active" : ""}`}
          aria-label={rightLabel}
          title={rightLabel}
          aria-pressed={rightOpen}
          onClick={onToggleRight}
        >
          <SidebarSimpleGlyph filled={rightOpen} size={18} />
        </button>
        <WindowControls />
      </div>
    </header>
  );
}
