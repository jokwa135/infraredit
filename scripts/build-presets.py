"""Build src/presets.generated.ts from researched IR code files.

Input: JSON files holding buttons copied verbatim from public IR databases
(Flipper-IRDB .ir files). Output: presets in the formats the native encoder
accepts. Nothing here invents a code; it only re-packs bits.

Usage: python build-presets.py <selection.json> <out.ts>
"""
import json
import re
import sys


def rev8(byte):
    return int(f"{byte:08b}"[::-1], 2)


def field(text, count):
    values = [int(part, 16) for part in text.split()]
    return (values + [0, 0, 0, 0])[:count]


def lsb_bits(value, count):
    return [(value >> i) & 1 for i in range(count)]


def pack(bits):
    width = (len(bits) + 3) // 4
    return f"{int(''.join(map(str, bits)), 2):0{width}X}"


def convert(button):
    """Return (app protocol, code) or None when the app cannot send it."""
    if button.get("type") == "raw":
        durations = []
        for value in button["data"].split():
            us = int(value)
            if us > 30000 and durations:
                break  # end of the first frame; the app adds its own gap
            durations.append(min(max(us, 10), 200000))
        if len(durations) % 2 == 0:
            durations = durations[:-1]  # must end on a mark
        if not 11 <= len(durations) <= 512:
            return None
        return "RAW", " ".join(map(str, durations))
    protocol = button.get("protocol", "")
    if protocol == "NEC":
        (a,), (c,) = field(button["address"], 1), field(button["command"], 1)
        wire = [a, a ^ 0xFF, c, c ^ 0xFF]
        return "NEC", "".join(f"{rev8(b):02X}" for b in wire)
    if protocol == "NECext":
        wire = field(button["address"], 2) + field(button["command"], 2)
        return "NEC", "".join(f"{rev8(b):02X}" for b in wire)
    if protocol == "Samsung32":
        (a,), (c,) = field(button["address"], 1), field(button["command"], 1)
        wire = [a, a, c, c ^ 0xFF]
        return "Samsung", "".join(f"{rev8(b):02X}" for b in wire)
    if protocol in ("SIRC", "SIRC15", "SIRC20"):
        address_bits = {"SIRC": 5, "SIRC15": 8, "SIRC20": 13}[protocol]
        address = int.from_bytes(bytes(field(button["address"], 2)), "little")
        (command,) = field(button["command"], 1)
        return "Sony SIRC", pack(lsb_bits(command, 7) + lsb_bits(address, address_bits))
    if protocol == "RC5":
        (a,), (c,) = field(button["address"], 1), field(button["command"], 1)
        if c > 63:
            return None
        return "RC5", f"{(a & 31) << 6 | c:03X}"
    return None


ICONS = [
    (r"netflix", "netflix"),
    (r"power.?off|^off$|standby", "power-off"),
    (r"power|^on$|on/off", "power"),
    (r"vol.*(up|\+)|volume \+", "volume-up"),
    (r"vol.*(dn|down|-)|volume -", "volume-down"),
    (r"mute", "mute"),
    (r"(ch|pg|prog|page).*(next|up|\+)", "channel-up"),
    (r"(ch|pg|prog|page).*(prev|dn|down|-)", "channel-down"),
    (r"temp.*(up|\+)|warmer", "temp-up"),
    (r"temp.*(dn|down|-)|cooler", "temp-down"),
    (r"pause|stop", "pause"),
    (r"play|next|prev|rew|fwd|forward", "play"),
    (r"home|smart", "home"),
    (r"source|input|hdmi|optical|aux|bluetooth|^bt$|tv/av|^tv$|^av$|usb", "input"),
    (r"guide|epg|info", "guide"),
    (r"menu", "menu"),
    (r"back|exit|return", "back"),
    (r"^ok$|enter|select", "ok"),
    (r"^up$|cursor up", "up"),
    (r"^down$|cursor down", "down"),
    (r"^left$", "left"),
    (r"^right$", "right"),
    (r"swing|oscill", "swing"),
    (r"timer|sleep", "timer"),
    (r"cool", "snowflake"),
    (r"heat|warm", "heat"),
    (r"auto", "auto"),
    (r"fan|speed|mist", "fan"),
    (r"light|bright|dim|red|green|blue|white|flash|fade|strobe|smooth|color|colour|rgb|mode", "light"),
]
NAMES = {
    "vol_up": "Volume up", "vol_dn": "Volume down", "ch_next": "Channel up", "ch_prev": "Channel down",
    "vol+": "Volume up", "vol-": "Volume down", "ch+": "Channel up", "ch-": "Channel down",
    "pwr_sw": "Power", "tmp_up": "Temp up", "tmp_dn": "Temp down", "fanspeed": "Fan speed",
    "airswing": "Air swing", "set_cncl": "Set / Cancel", "on/off": "Power", "on-off": "Power", "on_off": "Power",
}


def icon_for(name):
    lowered = name.lower().replace("_", " ")
    for pattern, icon in ICONS:
        if re.search(pattern, lowered):
            return icon
    return "settings"


def nice(name):
    if name.lower() in NAMES:
        return NAMES[name.lower()]
    text = name.replace("_", " ").strip()
    if text.isupper() and len(text) > 3:
        text = text.capitalize()
    return text[:1].upper() + text[1:]


def main():
    selection = json.load(open(sys.argv[1], encoding="utf-8"))
    cache = {}
    remotes, report = [], []
    for item in selection["remotes"]:
        if "manual" in item:
            # Codes already in the app's own format, each traceable to item["source"].
            device = {"source": item["source"], "buttons": []}
            manual = [{"name": b["name"], "icon": icon_for(b["name"]), "code": b["code"], "protocol": item["protocol"]} for b in item["manual"]]
        else:
            data = cache.setdefault(item["file"], json.load(open(item["file"], encoding="utf-8")))
            device = data["devices"][item["index"]]
            manual = []
        skip = re.compile(item.get("skip", r"^unknown$"), re.I)
        buttons, protocols, dropped, seen = list(manual), set(), 0, set()
        for button in device["buttons"]:
            name = nice(str(button.get("name", "")))
            if skip.search(name) or name.lower() in seen:
                continue
            converted = convert(button)
            if not converted:
                dropped += 1
                continue
            seen.add(name.lower())
            protocols.add(converted[0])
            buttons.append({"name": name, "icon": icon_for(name), "code": converted[1], "protocol": converted[0]})
        buttons = buttons[: item.get("limit", 40)]
        used = [b["protocol"] for b in buttons]
        protocol = max(set(used), key=used.count) if used else "NEC"
        remotes.append({
            "id": item["id"], "brand": item["brand"], "name": item["name"], "model": item["model"],
            "category": item["category"], "protocol": protocol, "frequency": item.get("frequency", 38),
            "description": item["description"], "tags": item["tags"], "installed": bool(item.get("installed")),
            "source": device["source"],
            "buttons": [
                {"name": b["name"], "icon": b["icon"], "code": b["code"], **({"protocol": b["protocol"]} if b["protocol"] != protocol else {})}
                for b in buttons
            ],
        })
        report.append(f"{item['id']}: {len(buttons)} buttons, {protocol}, dropped {dropped}")
    body = json.dumps(remotes, indent=2, ensure_ascii=False)
    with open(sys.argv[2], "w", encoding="utf-8", newline="\n") as out:
        out.write("// Generated by scripts/build-presets.py from public IR code databases. Do not edit by hand.\n")
        out.write('import type { SampleRemote } from "./types";\n\n')
        out.write("export type SourcedRemote = SampleRemote & { installed: boolean; source: string };\n\n")
        out.write(f"export const sourcedRemotes: SourcedRemote[] = {body};\n")
    print("\n".join(report))


if __name__ == "__main__":
    main()
