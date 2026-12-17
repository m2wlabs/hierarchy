"use client";

import Link from "next/link";
import Logo from "@/components/ui/Logo";
import { SidebarSimpleGlyph } from "@/components/ui/Icon";

export type TitlebarStagePhase = {
  stage: string;
  phase: string;
};

export type TitlebarProps = {
  leftOpen?: boolean;
  rightOpen?: boolean;
  onToggleLeft?: () => void;
  onToggleRight?: () => void;
  leftLabel?: string;
  rightLabel?: string;
  stagePhase?: TitlebarStagePhase | null;
};

export default function Titlebar({
  leftOpen = true,
  rightOpen = true,
  onToggleLeft,
  onToggleRight,
  leftLabel = "Toggle left sidebar",
  rightLabel = "Toggle right sidebar",
  stagePhase = null,
}: TitlebarProps) {
  return (
    <header className="titlebar">
      <div className="titlebar__left">
        <Link
          href="/brand"
          className="titlebar__brand"
          aria-label="Hierarchy — brand guidelines"
          title="Brand guidelines"
        >
          <Logo width={25} height={30} className="titlebar__mark" />
          <span className="titlebar__app">Hierarchy</span>
        </Link>
        <button
          type="button"
          className="titlebar__toggle"
          aria-label={leftLabel}
          title={leftLabel}
          aria-pressed={leftOpen}
          onClick={onToggleLeft}
        >
          <SidebarSimpleGlyph filled={leftOpen} size={20} />
        </button>
      </div>

      {stagePhase ? (
        <div
          className="titlebar__stage"
          aria-label={`Stage ${stagePhase.stage} ${stagePhase.phase}`}
        >
          <span className="titlebar__stage-name">{stagePhase.stage}</span>
          <span className="titlebar__stage-phase">{stagePhase.phase}</span>
        </div>
      ) : null}

      <div className="titlebar__right">
        <button
          type="button"
          className="titlebar__toggle"
          aria-label={leftLabel}
          title={leftLabel}
          aria-pressed={leftOpen}
          onClick={onToggleLeft}
        >
          <SidebarSimpleGlyph size={20} />
        </button>
        <button
          type="button"
          className="titlebar__toggle titlebar__toggle--flipped"
          aria-label={rightLabel}
          title={rightLabel}
          aria-pressed={rightOpen}
          onClick={onToggleRight}
        >
          <SidebarSimpleGlyph size={20} />
        </button>
      </div>
    </header>
  );
}
