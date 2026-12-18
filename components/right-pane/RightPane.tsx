"use client";

import RightSidebar from "@/components/shell/RightSidebar";
import type { RightTabId } from "@/components/shell/Titlebar";
import BrowserPane from "./BrowserPane";
import OpenFilePane from "./OpenFilePane";
import PluginsPane from "./PluginsPane";
import ReviewPane from "./ReviewPane";
import SideQuestionPane from "./SideQuestionPane";
import TerminalPane from "./TerminalPane";

export default function RightPane({
  activeTabId,
  showLauncher,
  selectedTaskId,
  onSelectTab,
  onSelectTask,
  onClearSelection,
}: {
  activeTabId: RightTabId | null;
  showLauncher: boolean;
  selectedTaskId: string | null;
  onSelectTab: (id: RightTabId) => void;
  onSelectTask: (taskId: string) => void;
  onClearSelection: () => void;
}) {
  if (showLauncher || !activeTabId) {
    return <RightSidebar onSelectTab={onSelectTab} />;
  }
  if (activeTabId === "review") {
    return <ReviewPane selectedTaskId={selectedTaskId} onSelectTask={onSelectTask} onClearSelection={onClearSelection} />;
  }
  if (activeTabId === "open-file") return <OpenFilePane selectedTaskId={selectedTaskId} />;
  if (activeTabId === "terminal") return <TerminalPane />;
  if (activeTabId === "browser") return <BrowserPane />;
  if (activeTabId === "side-question") return <SideQuestionPane selectedTaskId={selectedTaskId} />;
  return <PluginsPane />;
}
