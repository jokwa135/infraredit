import type { Appliance, ButtonIcon, Category, IRButton, Protocol } from "../types";

const uid = (prefix: string) =>
  `${prefix}-${Math.random().toString(36).slice(2, 8)}${Date.now().toString(36).slice(-3)}`;

const rev8 = (byte: number) => {
  let out = 0;
  for (let i = 0; i < 8; i++) {
    out = (out << 1) | ((byte >> i) & 1);
  }
  return out & 0xff;
};

const parseHexBytes = (text: string, count: number): number[] => {
  const parts = text
    .trim()
    .split(/\s+/)
    .filter(Boolean)
    .map((p) => parseInt(p, 16) & 0xff);
  while (parts.length < count) parts.push(0);
  return parts.slice(0, count);
};

const lsbBits = (value: number, count: number): number[] =>
  Array.from({ length: count }, (_, i) => (value >> i) & 1);

const packBits = (bits: number[]): string => {
  const width = Math.ceil(bits.length / 4);
  const val = bits.reduce((acc, bit) => (acc << 1) | bit, 0);
  return val.toString(16).toUpperCase().padStart(width, "0");
};

const ICON_RULES: [RegExp, ButtonIcon][] = [
  [/netflix/i, "netflix"],
  [/power.?off|^off$|standby/i, "power-off"],
  [/power|^on$|on\/off/i, "power"],
  [/vol.*(up|\+)|volume \+/i, "volume-up"],
  [/vol.*(dn|down|-)|volume -/i, "volume-down"],
  [/mute/i, "mute"],
  [/(ch|pg|prog|page).*(next|up|\+)/i, "channel-up"],
  [/(ch|pg|prog|page).*(prev|dn|down|-)/i, "channel-down"],
  [/temp.*(up|\+)|warmer/i, "temp-up"],
  [/temp.*(dn|down|-)|cooler/i, "temp-down"],
  [/pause|stop/i, "pause"],
  [/play|next|prev|rew|fwd/i, "play"],
  [/home|smart/i, "home"],
  [/source|input|hdmi|optical|aux|bt|bluetooth|tv\/av|usb/i, "input"],
  [/guide|epg|info/i, "guide"],
  [/menu/i, "menu"],
  [/back|exit|return/i, "back"],
  [/^ok$|enter|select/i, "ok"],
  [/^up$|cursor up/i, "up"],
  [/^down$|cursor down/i, "down"],
  [/^left$/i, "left"],
  [/^right$/i, "right"],
  [/swing|oscill/i, "swing"],
  [/timer|sleep/i, "timer"],
  [/cool/i, "snowflake"],
  [/heat|warm/i, "heat"],
  [/auto/i, "auto"],
  [/fan|speed|mist/i, "fan"],
  [/light|bright|dim|red|green|blue|white|flash|fade|strobe|smooth|color|rgb|mode/i, "light"],
];

const NICE_NAMES: Record<string, string> = {
  vol_up: "Volume up",
  vol_dn: "Volume down",
  ch_next: "Channel up",
  ch_prev: "Channel down",
  "vol+": "Volume up",
  "vol-": "Volume down",
  "ch+": "Channel up",
  "ch-": "Channel down",
  pwr_sw: "Power",
  tmp_up: "Temp up",
  tmp_dn: "Temp down",
  fanspeed: "Fan speed",
  airswing: "Air swing",
};

function iconFor(name: string): ButtonIcon {
  const lowered = name.toLowerCase().replace(/_/g, " ");
  for (const [pattern, icon] of ICON_RULES) {
    if (pattern.test(lowered)) return icon;
  }
  return "settings";
}

function niceName(raw: string): string {
  const key = raw.trim().toLowerCase();
  if (NICE_NAMES[key]) return NICE_NAMES[key];
  const text = raw.replace(/_/g, " ").trim();
  if (!text) return "Button";
  return text.charAt(0).toUpperCase() + text.slice(1);
}

function inferCategory(name: string): Category {
  const s = name.toLowerCase();
  if (/ac|air|climate|hvac|cool|heat/.test(s)) return "Climate";
  if (/soundbar|audio|speaker|amp|receiver|jbl|sonos|bose/.test(s)) return "Audio";
  if (/led|strip|lamp|light|bulb/.test(s)) return "Lighting";
  if (/fan|dyson|ventil/.test(s)) return "Fan";
  if (/proj|epson|benq/.test(s)) return "Projector";
  if (/tv|roku|box|apple|shield|fire/.test(s)) return "TV";
  return "Other";
}

export function exportRemotesJson(appliances: Appliance[]): string {
  return JSON.stringify(
    {
      app: "INFRAREDit",
      version: 1,
      exportedAt: new Date().toISOString(),
      remotes: appliances,
    },
    null,
    2
  );
}

export function importRemotesJson(text: string): Appliance[] {
  const parsed = JSON.parse(text) as { remotes?: unknown } | unknown[];
  const list = Array.isArray(parsed)
    ? parsed
    : Array.isArray(parsed?.remotes)
      ? parsed.remotes
      : null;
  if (!list || list.length === 0) {
    throw new Error("Invalid backup file");
  }
  return list.map((item) => {
    const raw = item as Partial<Appliance>;
    if (!raw || typeof raw.name !== "string" || !Array.isArray(raw.buttons)) {
      throw new Error("Invalid remote entry");
    }
    const protocol: Protocol = raw.protocol ?? "NEC";
    const category: Category = raw.category ?? inferCategory(raw.name);
    return {
      id: uid("app"),
      name: raw.name.trim() || "Imported Remote",
      brand: raw.brand ?? "",
      model: raw.model ?? "",
      room: raw.room ?? "",
      category,
      accent: raw.accent ?? "amber",
      protocol,
      frequency: typeof raw.frequency === "number" ? raw.frequency : 38,
      createdAt: Date.now(),
      buttons: raw.buttons
        .filter((b): b is IRButton => Boolean(b && typeof b.name === "string"))
        .map((b) => ({
          id: uid("btn"),
          name: b.name.trim() || "Button",
          icon: b.icon ?? iconFor(b.name),
          code: String(b.code ?? "").trim(),
          protocol: b.protocol ?? protocol,
          mapped: Boolean(String(b.code ?? "").trim()),
        })),
    };
  });
}

export function parseFlipperIr(text: string, filename = "Flipper Remote"): Appliance {
  if (!/Filetype:\s*IR signals file/i.test(text)) {
    throw new Error("Not a Flipper .ir file");
  }
  const blocks = text.split(/^#\s*$/m);
  const buttons: IRButton[] = [];
  let freq = 38;

  for (const block of blocks) {
    const fields: Record<string, string> = {};
    for (const line of block.split(/\r?\n/)) {
      const trimmed = line.trim();
      if (!trimmed || trimmed.startsWith("#")) continue;
      const idx = trimmed.indexOf(":");
      if (idx < 0) continue;
      fields[trimmed.slice(0, idx).trim().toLowerCase()] = trimmed.slice(idx + 1).trim();
    }
    if (!fields.name || !fields.type) continue;
    const name = niceName(fields.name);
    let converted: { protocol: Protocol; code: string } | null = null;

    if (fields.type === "raw" && fields.data) {
      if (fields.frequency) {
        const hz = parseInt(fields.frequency, 10);
        if (hz >= 30_000 && hz <= 56_000) freq = Math.round(hz / 1000);
      }
      const durations: number[] = [];
      for (const part of fields.data.split(/\s+/)) {
        const us = parseInt(part, 10);
        if (!Number.isFinite(us) || us <= 0) continue;
        if (us > 30_000 && durations.length > 0) break;
        durations.push(Math.min(Math.max(us, 10), 200_000));
      }
      if (durations.length % 2 === 0) durations.pop();
      if (durations.length >= 3 && durations.length <= 512) {
        converted = { protocol: "RAW", code: durations.join(" ") };
      }
    } else if (fields.type === "parsed" && fields.protocol && fields.address && fields.command) {
      const p = fields.protocol;
      if (p === "NEC") {
        const [a] = parseHexBytes(fields.address, 1);
        const [c] = parseHexBytes(fields.command, 1);
        const wire = [a, a ^ 0xff, c, c ^ 0xff];
        converted = {
          protocol: "NEC",
          code: wire.map((b) => rev8(b).toString(16).toUpperCase().padStart(2, "0")).join(""),
        };
      } else if (p === "NECext") {
        const wire = [...parseHexBytes(fields.address, 2), ...parseHexBytes(fields.command, 2)];
        converted = {
          protocol: "NEC",
          code: wire.map((b) => rev8(b).toString(16).toUpperCase().padStart(2, "0")).join(""),
        };
      } else if (p === "Samsung32") {
        const [a] = parseHexBytes(fields.address, 1);
        const [c] = parseHexBytes(fields.command, 1);
        const wire = [a, a, c, c ^ 0xff];
        converted = {
          protocol: "Samsung",
          code: wire.map((b) => rev8(b).toString(16).toUpperCase().padStart(2, "0")).join(""),
        };
      } else if (p === "SIRC" || p === "SIRC15" || p === "SIRC20") {
        const addrBits = p === "SIRC" ? 5 : p === "SIRC15" ? 8 : 13;
        const [a0, a1] = parseHexBytes(fields.address, 2);
        const address = a0 | (a1 << 8);
        const [cmd] = parseHexBytes(fields.command, 1);
        freq = 40;
        converted = {
          protocol: "Sony SIRC",
          code: packBits([...lsbBits(cmd, 7), ...lsbBits(address, addrBits)]),
        };
      } else if (p === "RC5" || p === "RC5X") {
        const [a] = parseHexBytes(fields.address, 1);
        const [c] = parseHexBytes(fields.command, 1);
        if (c <= 63) {
          freq = 36;
          const val = ((a & 31) << 6) | c;
          converted = { protocol: "RC5", code: val.toString(16).toUpperCase().padStart(3, "0") };
        }
      }
    }

    if (converted) {
      buttons.push({
        id: uid("btn"),
        name,
        icon: iconFor(name),
        code: converted.code,
        protocol: converted.protocol,
        mapped: true,
      });
    }
  }

  if (buttons.length === 0) {
    throw new Error("No supported IR signals found");
  }

  const baseName = filename.replace(/\.ir$/i, "").replace(/[_-]+/g, " ").trim() || "Flipper Remote";
  const category = inferCategory(baseName);
  const mainProtocol = buttons[0].protocol;

  return {
    id: uid("app"),
    name: baseName,
    brand: baseName.split(/\s+/)[0] || "",
    model: ".ir import",
    room: "",
    category,
    accent: "amber",
    protocol: mainProtocol,
    frequency: freq,
    buttons,
    createdAt: Date.now(),
  };
}
