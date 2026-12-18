export type AppTheme = "light" | "dark";

export const APP_THEME_SETTING_KEY = "ui.theme";

export const APP_THEME_OPTIONS: { label: string; value: AppTheme }[] = [
  { label: "Light", value: "light" },
  { label: "Dark", value: "dark" },
];

export function parseTheme(value: unknown): AppTheme | null {
  return value === "light" || value === "dark" ? value : null;
}

export function applyTheme(theme: AppTheme): void {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  root.dataset.theme = theme;
  root.style.colorScheme = theme;
}
