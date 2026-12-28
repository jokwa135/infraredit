import type { SVGProps } from "react";
import paths from "../assets/material/icons.json";
import opticalBoxes from "../assets/material/optical-boxes.json";
import type { ButtonIcon, Category } from "../types";

type SymbolName = keyof typeof paths;
type GlyphProps = SVGProps<SVGSVGElement>;

function createSymbol(name: SymbolName) {
  return function MaterialSymbol(props: GlyphProps) {
    const source = paths[name];
    return (
      <svg
        viewBox={opticalBoxes[name]}
        fill="currentColor"
        aria-hidden="true"
        data-symbol={name}
        {...props}
      >
        {source.paths.map((d, i) => (
          <path d={d} key={i} />
        ))}
      </svg>
    );
  };
}

const symbolCache = new Map<SymbolName, ReturnType<typeof createSymbol>>();
function symbol(name: SymbolName) {
  let glyph = symbolCache.get(name);
  if (!glyph) {
    glyph = createSymbol(name);
    symbolCache.set(name, glyph);
  }
  return glyph;
}

export const ArrowLeft = symbol("arrow_back");
export const ArrowRight = symbol("arrow_forward");
export const Check = symbol("check");
export const ChevronDown = symbol("keyboard_arrow_down");
export const MoreHorizontal = symbol("more_horiz");
export const Minus = symbol("remove");
export const Pencil = symbol("edit");
export const Plus = symbol("add");
export const RadioTower = symbol("remote_gen");
export const Refresh = symbol("refresh");
export const Search = symbol("search");
export const Settings2 = symbol("settings");
export const Square = symbol("stop");
export const Trash2 = symbol("delete");
export const X = symbol("close");

export function StarGlyph(props: GlyphProps) {
  return (
    <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" {...props}>
      <path d="M12 2.5l2.9 6 6.6.9-4.8 4.6 1.2 6.5L12 17.3l-5.9 3.2 1.2-6.5-4.8-4.6 6.6-.9L12 2.5z" />
    </svg>
  );
}

export function CoffeeGlyph(props: GlyphProps) {
  return (
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" {...props}>
      <path d="M17 8h1.5a3.5 3.5 0 0 1 0 7H17" />
      <path d="M4 8h13v6a5 5 0 0 1-5 5H9a5 5 0 0 1-5-5V8z" />
      <path d="M7 3.5v2M10.5 3.5v2M14 3.5v2" />
    </svg>
  );
}

export const buttonIcons: Record<ButtonIcon, SymbolName> = {
  power: "power_settings_new",
  "power-off": "power_settings_new",
  "volume-up": "volume_up",
  "volume-down": "volume_down",
  mute: "volume_off",
  "channel-up": "keyboard_arrow_up",
  "channel-down": "keyboard_arrow_down",
  play: "play_arrow",
  pause: "pause",
  home: "home",
  input: "input",
  settings: "settings",
  "temp-up": "add",
  "temp-down": "remove",
  fan: "mode_fan",
  swing: "air",
  snowflake: "ac_unit",
  heat: "heat_pump",
  auto: "auto_mode",
  timer: "timer",
  light: "lightbulb",
  menu: "menu",
  back: "undo",
  netflix: "netflix",
  ok: "radio_button_checked",
  up: "arrow_upward",
  down: "arrow_downward",
  left: "arrow_back",
  right: "arrow_forward",
  guide: "live_tv",
};

const categoryIcons: Record<Category, SymbolName> = {
  TV: "tv",
  Climate: "ac_unit",
  Audio: "speaker",
  Projector: "live_tv",
  Fan: "mode_fan",
  Lighting: "lightbulb",
  Other: "remote_gen",
};

export function ButtonGlyph({ icon, className }: { icon: ButtonIcon; className?: string }) {
  const Glyph = symbol(buttonIcons[icon]);
  return <Glyph className={className} />;
}

export function CategoryGlyph({ category, className }: { category: Category; className?: string }) {
  const Glyph = symbol(categoryIcons[category]);
  return <Glyph className={className} />;
}
