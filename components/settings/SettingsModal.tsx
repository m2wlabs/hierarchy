"use client";

import { useEffect, useRef, useState } from "react";
import Alert from "@/components/ui/Alert";
import Button from "@/components/ui/Button";
import IconButton from "@/components/ui/IconButton";
import KpiCard from "@/components/ui/KpiCard";
import NavItem from "@/components/ui/NavItem";
import ScrollArea from "@/components/ui/ScrollArea";
import Search from "@/components/ui/Search";
import Tabs from "@/components/ui/Tabs";
import { TablerIcon } from "@/components/ui/Icon";
import {
  SETTINGS_NAV,
  SETTINGS_SCREENS,
  type SettingsBlock,
  type SettingsScreenId,
} from "./settingsData";
import { SettingsRowView } from "./SettingsRows";
import SettingsSection from "./SettingsSection";

export type SettingsModalProps = {
  screen: SettingsScreenId;
  onSelectScreen: (screen: SettingsScreenId) => void;
  onClose: () => void;
};

function SettingsBlockView({ block }: { block: SettingsBlock }) {
  switch (block.kind) {
    case "kpis":
      return (
        <div className="settings-kpis">
          {block.items.map((item) => (
            <KpiCard
              key={item.label}
              label={item.label}
              value={item.value}
              delta={item.delta}
              foot={item.foot}
            />
          ))}
        </div>
      );
    case "alert":
      return (
        <div className="settings-block">
          <Alert tone={block.alert.tone} title={block.alert.title} text={block.alert.text} />
        </div>
      );
    case "section":
      return (
        <section className="settings-block" aria-label={block.label}>
          <h3 className="settings-section-label">{block.label}</h3>
          {block.rows.map((row, index) => (
            <SettingsRowView
              key={`${block.label}-${row.kind}-${row.title}-${index}`}
              row={row}
            />
          ))}
          {block.alert ? (
            <Alert tone={block.alert.tone} title={block.alert.title} text={block.alert.text} />
          ) : null}
        </section>
      );
    default:
      return null;
  }
}

export default function SettingsModal({
  screen,
  onSelectScreen,
  onClose,
}: SettingsModalProps) {
  const bodyRef = useRef<HTMLDivElement>(null);
  const current = SETTINGS_SCREENS[screen];
  const [appearanceOpen, setAppearanceOpen] = useState(screen === "appearance");
  const [appearanceSubitem, setAppearanceSubitem] = useState(0);

  useEffect(() => {
    const region = bodyRef.current;
    if (region) region.scrollTop = 0;
  }, [screen]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

  return (
    <div
      className="settings-overlay"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        className="settings-modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby="settings-dialog-title"
        onMouseDown={(event) => event.stopPropagation()}
      >
        <aside className="settings-sidebar" aria-label="Settings sections">
          <Search placeholder="Search settings" shortcut="⌘" variant="flat" />
          <ScrollArea className="settings-sidebar__scroll">
            <nav className="settings-nav" aria-label="Settings">
              {SETTINGS_NAV.map((item) =>
                item.kind === "section" ? (
                  <SettingsSection
                    key={item.id}
                    icon={item.icon}
                    label={item.label}
                    expanded={appearanceOpen}
                    onToggle={() => setAppearanceOpen((open) => !open)}
                    subitems={item.subitems}
                    activeSubitem={appearanceSubitem}
                    onSelectSubitem={(index) => {
                      setAppearanceSubitem(index);
                      onSelectScreen("appearance");
                    }}
                  />
                ) : (
                  <NavItem
                    key={item.id}
                    icon={item.icon}
                    label={item.label}
                    active={item.id === screen}
                    showDisclosure
                    onClick={() => onSelectScreen(item.id)}
                  />
                ),
              )}
            </nav>
          </ScrollArea>
        </aside>

        <div className="settings-content">
          <div className="settings-topbar">
            <div className="settings-crumbbar">
              <span className="settings-crumb">Settings</span>
              <span className="settings-crumb__sep" aria-hidden="true">
                <TablerIcon name="chevron-right" size={12} />
              </span>
              <span className="settings-crumb settings-crumb--current" aria-current="page">
                {current.crumb}
              </span>
            </div>
            <IconButton icon="x" label="Close settings" size={28} iconSize={16} onClick={onClose} />
          </div>

          <ScrollArea className="settings-body-scroll" regionRef={bodyRef}>
            <div className="settings-body" key={screen}>
              <header className="settings-page-head">
                <h2 className="settings-page-title" id="settings-dialog-title">
                  {current.title}
                </h2>
                <p className="settings-page-desc">{current.description}</p>
              </header>
              {current.tabs ? (
                <Tabs key={screen} items={current.tabs} ariaLabel={`${current.title} tabs`} />
              ) : null}
              {current.blocks.map((block, index) => (
                <SettingsBlockView key={`${screen}-${index}`} block={block} />
              ))}
            </div>
          </ScrollArea>

          <footer className="settings-foot">
            <span className="settings-foot__note">{current.footerNote}</span>
            <span className="settings-foot__spacer" aria-hidden="true" />
            <div className="settings-foot__actions">
              <Button tone="ghost">Reset to defaults</Button>
              <Button tone="secondary" onClick={onClose}>
                Cancel
              </Button>
              <Button tone="primary" onClick={onClose}>
                Save changes
              </Button>
            </div>
          </footer>
        </div>
      </div>
    </div>
  );
}
