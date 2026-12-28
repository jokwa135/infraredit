import type { Appliance } from "../types";

// Retain saved IDs and codes, but do not expose the old room-based demo labels.
const legacyLabels: Record<string, { old: string; device: string }> = {
  "app-living-tv": { old: "Living room TV", device: "Samsung TV" },
  "app-bedroom-ac": { old: "Bedroom AC", device: "LG AC" },
  "app-studio-soundbar": { old: "Studio soundbar", device: "Sonos soundbar" },
};

export function deviceName(device: Appliance): string {
  const legacy = legacyLabels[device.id];
  return legacy && device.name === legacy.old ? legacy.device : device.name;
}
