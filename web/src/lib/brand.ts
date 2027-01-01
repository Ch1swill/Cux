import dark from "../assets/cux-dark.svg?no-inline";
import light from "../assets/cux-light.svg?no-inline";

// Bundle the same SVG for the page and the tab so each redesign gets a fresh asset URL.
export const brandIcons = { dark, light } as const;

// Keep the stored server identity and Emby discovery name independent of the Web brand.
export function displayServerName(value?: string | null) {
  const name = value?.trim();
  return !name || name === "Lux Server" ? "Cux Server" : name;
}

export function browserTitle(value?: string | null) {
  const name = displayServerName(value);
  return name === "Cux Server" || name === "Cux" ? "Cux" : `${name} - Cux`;
}
