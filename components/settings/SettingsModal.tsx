"use client";

import { useEffect, useRef, useState } from "react";
import Button from "@/components/ui/Button";
import IconButton from "@/components/ui/IconButton";
import NavItem from "@/components/ui/NavItem";
import ScrollArea from "@/components/ui/ScrollArea";
import Search from "@/components/ui/Search";
import Tabs from "@/components/ui/Tabs";
import { TablerIcon } from "@/components/ui/Icon";
import {
  SETTINGS_NAV,
  SETTINGS_SCREENS,
  type SettingsScreenId,
} from "./settingsData";
import LiveSettingsPanel from "./LiveSettingsPanel";
import SettingsSection from "./SettingsSection";

export type SettingsModalProps = {
  screen: SettingsScreenId;
  onSelectScreen: (screen: SettingsScreenId) => void;
  onClose: () => void;
};

export default function SettingsModal({
  screen,
  onSelectScreen,
  onClose,
}: SettingsModalProps) {
  const bodyRef = useRef<HTMLDivElement>(null);
  const current = SETTINGS_SCREENS[screen];
  const [appearanceOpen, setAppearanceOpen] = useState(screen === "appearance");
  const [appearanceSubitem, setAppearanceSubitem] = useState(0);
  const [searchQuery, setSearchQuery] = useState("");
  const [tabState, setTabState] = useState<{ screen: SettingsScreenId; index: number }>({
    screen,
    index: 0,
  });

  const activeTab = tabState.screen === screen ? tabState.index : 0;
  const panelTab = screen === "appearance" ? appearanceSubitem : activeTab;
  const setActiveTab = (index: number) => setTabState({ screen, index });

  const filteredNav = searchQuery.trim()
    ? SETTINGS_NAV.filter((item) => {
        const needle = searchQuery.trim().toLowerCase();
        const meta = SETTINGS_SCREENS[item.id];
        if (item.label.toLowerCase().includes(needle)) return true;
        if (meta.description.toLowerCase().includes(needle)) return true;
        if (meta.tabs?.some((tab) => tab.toLowerCase().includes(needle))) return true;
        if (item.kind === "section" && item.subitems.some((sub) => sub.toLowerCase().includes(needle))) return true;
        return false;
      })
    : SETTINGS_NAV;

  useEffect(() => {
    const region = bodyRef.current;
    if (region) region.scrollTop = 0;
  }, [screen, panelTab]);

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
          <Search
            placeholder="Search settings"
            shortcut="⌘"
            variant="flat"
            value={searchQuery}
            onChange={setSearchQuery}
          />
          <ScrollArea className="settings-sidebar__scroll">
            <nav className="settings-nav" aria-label="Settings">
              {filteredNav.map((item) =>
                item.kind === "section" ? (
                  <SettingsSection
                    key={item.id}
                    icon={item.icon}
                    label={item.label}
                    expanded={appearanceOpen || searchQuery.trim().length > 0}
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
                    onClick={() => {
                      setTabState({ screen: item.id, index: 0 });
                      onSelectScreen(item.id);
                    }}
                  />
                ),
              )}
              {filteredNav.length === 0 ? (
                <p className="s-row__desc settings-empty-search">No matching settings section.</p>
              ) : null}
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
            <IconButton icon="x" label="Close settings" size={24} iconSize={14} onClick={onClose} />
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
                <Tabs
                  key={screen}
                  items={current.tabs}
                  value={activeTab}
                  onChange={setActiveTab}
                  ariaLabel={`${current.title} tabs`}
                />
              ) : null}
              <LiveSettingsPanel screen={screen} activeTab={panelTab} />
            </div>
          </ScrollArea>

          <footer className="settings-foot">
            <span className="settings-foot__note">
              Each row saves directly to the Hub; there is no draft state.
            </span>
            <span className="settings-foot__spacer" aria-hidden="true" />
            <div className="settings-foot__actions">
              <Button tone="secondary" onClick={onClose}>
                Close
              </Button>
            </div>
          </footer>
        </div>
      </div>
    </div>
  );
}
