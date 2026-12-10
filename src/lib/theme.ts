export type ThemeId = "system" | "paper" | "violet" | "forest" | "midnight";

export const THEME_STORAGE_KEY = "easycptrans.ui.theme";

export const THEMES: Array<{
  id: ThemeId;
  preview: [canvas: string, surface: string, accent: string];
}> = [
  { id: "system", preview: ["#eef2f7", "#ffffff", "#2563eb"] },
  { id: "paper", preview: ["#f3ecdf", "#fffdf8", "#b45309"] },
  { id: "violet", preview: ["#eee8f8", "#fdfcff", "#7c3aed"] },
  { id: "forest", preview: ["#e5efe3", "#fbfdfa", "#167a4d"] },
  { id: "midnight", preview: ["#070c18", "#151f31", "#0e7490"] },
];

export function parseTheme(value: string | null): ThemeId {
  return THEMES.some((theme) => theme.id === value) ? (value as ThemeId) : "system";
}

export function readTheme(): ThemeId {
  try {
    return parseTheme(localStorage.getItem(THEME_STORAGE_KEY));
  } catch {
    return "system";
  }
}

export function applyTheme(theme: ThemeId) {
  const dark =
    theme === "midnight" ||
    (theme === "system" && window.matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.dataset.theme = theme;
  document.documentElement.dataset.colorScheme = dark ? "dark" : "light";
}

export function saveTheme(theme: ThemeId) {
  try {
    localStorage.setItem(THEME_STORAGE_KEY, theme);
  } catch {
    // The live preview still works when storage is unavailable.
  }
}
