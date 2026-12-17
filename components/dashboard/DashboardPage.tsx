"use client";

import { useState } from "react";
import LeftSidebar from "@/components/shell/LeftSidebar";
import RightSidebar from "@/components/shell/RightSidebar";
import Titlebar from "@/components/shell/Titlebar";

export default function DashboardPage() {
  const [leftOpen, setLeftOpen] = useState(true);
  const [rightOpen, setRightOpen] = useState(true);

  return (
    <div className="app-screen">
      <Titlebar
        leftOpen={leftOpen}
        rightOpen={rightOpen}
        onToggleLeft={() => setLeftOpen((open) => !open)}
        onToggleRight={() => setRightOpen((open) => !open)}
        leftLabel="Toggle left sidebar"
        rightLabel="Toggle right sidebar"
      />
      <div className="app-body">
        <div className="sidebar-slot sidebar-slot--left" data-open={leftOpen}>
          <LeftSidebar activePage="overview" />
        </div>
        <main className="app-main" aria-label="Dashboard workspace" />
        <div className="sidebar-slot sidebar-slot--right" data-open={rightOpen}>
          <RightSidebar />
        </div>
      </div>
    </div>
  );
}
