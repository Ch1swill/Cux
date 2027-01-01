// Keep the stored server identity and Emby discovery name independent of the Web brand.
export function displayServerName(value?: string | null) {
  const name = value?.trim();
  return !name || name === "Lux Server" ? "Cux Server" : name;
}

export function browserTitle(value?: string | null) {
  const name = displayServerName(value);
  return name === "Cux Server" || name === "Cux" ? "Cux" : `${name} - Cux`;
}
