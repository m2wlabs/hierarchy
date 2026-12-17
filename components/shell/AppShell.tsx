"use client";

import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import SettingsModal from "@/components/settings/SettingsModal";
import type { SettingsScreenId } from "@/components/settings/settingsData";

type AppShellContextValue = {
  openSettings: (screen?: SettingsScreenId) => void;
  closeSettings: () => void;
};

const AppShellContext = createContext<AppShellContextValue | null>(null);

export function useAppShell(): AppShellContextValue {
  const context = useContext(AppShellContext);
  if (!context) {
    throw new Error("useAppShell must be used inside <AppShell>.");
  }
  return context;
}

export default function AppShell({ children }: { children: ReactNode }) {
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsScreen, setSettingsScreen] = useState<SettingsScreenId>("model");

  const openSettings = useCallback((screen?: SettingsScreenId) => {
    if (screen) setSettingsScreen(screen);
    setSettingsOpen(true);
  }, []);

  const closeSettings = useCallback(() => {
    setSettingsOpen(false);
  }, []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key === ",") {
        event.preventDefault();
        setSettingsOpen(true);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const value = useMemo<AppShellContextValue>(
    () => ({ openSettings, closeSettings }),
    [openSettings, closeSettings],
  );

  return (
    <AppShellContext.Provider value={value}>
      {children}
      {settingsOpen ? (
        <SettingsModal
          screen={settingsScreen}
          onSelectScreen={setSettingsScreen}
          onClose={closeSettings}
        />
      ) : null}
    </AppShellContext.Provider>
  );
}
