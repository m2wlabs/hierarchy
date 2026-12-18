"use client";

import { useEffect, useRef, useState } from "react";
import Breadcrumb from "@/components/ui/Breadcrumb";
import Button from "@/components/ui/Button";
import IconButton from "@/components/ui/IconButton";
import NavItem from "@/components/ui/NavItem";
import ScrollArea from "@/components/ui/ScrollArea";
import Search from "@/components/ui/Search";
import Tabs from "@/components/ui/Tabs";
import { useHub } from "@/lib/hub/react";
import { useHubWorkspace } from "@/lib/hub/react/workspace";
import {
  SETTINGS_NAV_GROUPS,
  SETTINGS_SCREENS,
  type SettingsScreenId,
} from "./settingsData";
import LiveSettingsPanel from "./LiveSettingsPanel";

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
  const { available } = useHub();
  const { workspace } = useHubWorkspace();
  const current = SETTINGS_SCREENS[screen] ?? SETTINGS_SCREENS.hierarchy;
  const [searchQuery, setSearchQuery] = useState("");
  const [tabState, setTabState] = useState<{ screen: SettingsScreenId; index: number }>({
    screen,
    index: 0,
  });

  const activeTab = tabState.screen === screen ? tabState.index : 0;
  const setActiveTab = (index: number) => setTabState({ screen, index });

  const needle = searchQuery.trim().toLowerCase();
  const filteredGroups = SETTINGS_NAV_GROUPS.map((group) => ({
    ...group,
    items: needle
      ? group.items.filter((item) => {
          const meta = SETTINGS_SCREENS[item.id];
          if (item.label.toLowerCase().includes(needle)) return true;
          if (meta.description.toLowerCase().includes(needle)) return true;
          if (meta.tabs.some((tab) => tab.toLowerCase().includes(needle))) return true;
          if (meta.keywords.some((keyword) => keyword.includes(needle))) return true;
          return false;
        })
      : group.items,
  })).filter((group) => group.items.length > 0);

  useEffect(() => {
    const region = bodyRef.current;
    if (region) region.scrollTop = 0;
  }, [screen, activeTab]);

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

  const scopeLabel = workspace ? `Workspace · ${workspace.name}` : "Computer scope";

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
          <div className="settings-scope-chip" title={scopeLabel}>
            <span
              className={`settings-scope-chip__dot${available ? " is-live" : ""}`}
              aria-hidden="true"
            />
            <span className="settings-scope-chip__label">{scopeLabel}</span>
            <span className="settings-scope-chip__tag">{available ? "Live" : "Offline"}</span>
          </div>
          <ScrollArea className="settings-sidebar__scroll">
            <nav className="settings-nav" aria-label="Settings">
              {filteredGroups.map((group) => (
                <div key={group.id} className="settings-nav-group">
                  <span className="settings-nav-group__label">{group.label}</span>
                  <div className="settings-nav-group__items">
                    {group.items.map((item) => (
                      <NavItem
                        key={item.id}
                        icon={item.icon}
                        label={item.label}
                        active={item.id === screen}
                        onClick={() => {
                          setTabState({ screen: item.id, index: 0 });
                          onSelectScreen(item.id);
                        }}
                      />
                    ))}
                  </div>
                </div>
              ))}
              {filteredGroups.length === 0 ? (
                <p className="s-row__desc settings-empty-search">No matching settings section.</p>
              ) : null}
            </nav>
          </ScrollArea>
        </aside>

        <div className="settings-content">
          <div className="settings-topbar">
            <Breadcrumb
              className="settings-topbar__crumb"
              items={["Settings", current.crumb]}
            />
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
              <Tabs
                key={screen}
                items={current.tabs}
                value={activeTab}
                onChange={setActiveTab}
                ariaLabel={`${current.title} tabs`}
              />
              <LiveSettingsPanel screen={screen} activeTab={activeTab} />
            </div>
          </ScrollArea>

          <footer className="settings-foot">
            <span className="settings-foot__note">
              Changes save directly to local Hub · Audited
            </span>
            <div className="settings-foot__actions">
              <kbd className="settings-foot__hint">Esc</kbd>
              <Button
                tone="secondary"
                size="sm"
                className="settings-foot__close"
                onClick={onClose}
              >
                Close
              </Button>
            </div>
          </footer>
        </div>
      </div>
    </div>
  );
}
