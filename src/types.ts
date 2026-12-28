export type Category =
  | "TV"
  | "Climate"
  | "Audio"
  | "Projector"
  | "Fan"
  | "Lighting"
  | "Other";

export type Accent = "amber" | "blue" | "violet" | "teal" | "rose" | "emerald" | "orange";

export type ButtonIcon =
  | "power"
  | "power-off"
  | "volume-up"
  | "volume-down"
  | "mute"
  | "channel-up"
  | "channel-down"
  | "play"
  | "pause"
  | "home"
  | "input"
  | "settings"
  | "temp-up"
  | "temp-down"
  | "fan"
  | "swing"
  | "snowflake"
  | "heat"
  | "auto"
  | "timer"
  | "light"
  | "menu"
  | "back"
  | "netflix"
  | "ok"
  | "up"
  | "down"
  | "left"
  | "right"
  | "guide";

export type Protocol =
  | "NEC"
  | "Samsung"
  | "Panasonic A75C2454"
  | "LG"
  | "RC5"
  | "Sony SIRC"
  | "RAW";

export type OutputPort = "Front" | "Rear" | "Center" | "Side";

export interface IRButton {
  id: string;
  name: string;
  icon: ButtonIcon;
  code: string;
  protocol: Protocol;
  mapped: boolean;
}

export interface Appliance {
  id: string;
  name: string;
  brand: string;
  model: string;
  room: string;
  category: Category;
  accent: Accent;
  protocol: Protocol;
  frequency: number;
  buttons: IRButton[];
  sampleId?: string;
  createdAt: number;
}

export interface SampleButton {
  name: string;
  icon: ButtonIcon;
  code: string;
  protocol?: Protocol;
}

export interface SampleRemote {
  id: string;
  brand: string;
  name: string;
  model: string;
  category: Category;
  protocol: Protocol;
  frequency: number;
  description: string;
  tags: string[];
  buttons: SampleButton[];
}

export interface Settings {
  port: OutputPort;
  audioDevice: string;
  outputLevel: number;
  fullHardwareGain: boolean;
  singleLed: boolean;
  protocol: Protocol;
  carrierKhz: number;
  gapMs: number;
  maxDurationSec: number;
  spaceToStop: boolean;
}

export interface BlastState {
  applianceId: string;
  buttonId: string;
  active: boolean;
  startedAt: number;
  elapsedMs: number;
  bursts: number;
  gapMs: number;
  code: string;
}
