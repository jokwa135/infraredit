import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ChangeEvent,
  type ReactNode,
} from "react";
import {
  ArrowLeft,
  ArrowRight,
  ButtonGlyph,
  buttonIcons,
  CategoryGlyph,
  Check,
  CoffeeGlyph,
  Minus,
  MoreHorizontal,
  Pencil,
  Plus,
  Refresh,
  Search,
  Settings2,
  Square,
  StarGlyph,
  Trash2,
  X,
} from "../ui/remote-icons";
import infrareditIcon from "../assets/Logo-Icon-SVG/Infraredit.svg";
import { AppProvider, useApp } from "../store";
import { categoryMeta, sampleRemotes } from "../data";
import { GlassSelect } from "../ui/GlassSelect";
import { deviceName } from "../utils/device-name";
import {
  exportRemotesJson,
  importRemotesJson,
  parseFlipperIr,
} from "../lib/importExport";
import {
  captureIr,
  isTauriRuntime,
  listCaptureInputs,
  openExternalUrl,
  windowAction,
  type CaptureInput,
} from "../lib/tauri";
import type {
  Appliance,
  ButtonIcon,
  Category,
  IRButton,
  OutputPort,
  Protocol,
} from "../types";
import "./infraredit.css";

const APP_VERSION = "v1.0.0";
const GITHUB_URL = "https://github.com/jokwa135/infraredit";
const COFFEE_URL = "https://buymeacoffee.com/jokwa135";

type View = "add" | "edit" | "settings" | "button" | "about" | "remove" | null;
type SettingsTab = "output" | "library" | "about";

const protocols: Protocol[] = [
  "NEC",
  "Samsung",
  "LG",
  "Sony SIRC",
  "RC5",
  "RAW",
  "Panasonic A75C2454",
];

const protocolLabels: Record<Protocol, string> = {
  NEC: "NEC32",
  Samsung: "Samsung",
  LG: "LG 28-bit",
  "Sony SIRC": "Sony SIRC",
  RC5: "Philips RC5",
  RAW: "RAW / Pronto",
  "Panasonic A75C2454": "Panasonic",
};

const protocolOptions = protocols.map((value) => ({ value, label: protocolLabels[value] }));

const codeRules: Record<Protocol, { pattern: RegExp; placeholder: string; maxLength: number }> = {
  NEC: { pattern: /^[a-f\d]{8}$/i, placeholder: "20DF10EF", maxLength: 8 },
  Samsung: { pattern: /^[a-f\d]{8}$/i, placeholder: "E0E040BF", maxLength: 8 },
  "Panasonic A75C2454": { pattern: /^[a-f\d]{8}$/i, placeholder: "33339191", maxLength: 8 },
  LG: { pattern: /^[a-f\d]{7}$/i, placeholder: "88C0051", maxLength: 7 },
  RC5: { pattern: /^[a-f\d]{3}$/i, placeholder: "00C", maxLength: 3 },
  "Sony SIRC": {
    pattern: /^([a-f\d]{3}|[0-7][a-f\d]{3}|[a-f\d]{5})$/i,
    placeholder: "A90",
    maxLength: 5,
  },
  RAW: {
    pattern: /^([+-]?\d+([\s,]+[+-]?\d+)*|0000(\s+[0-9a-f]{4}){5,})$/i,
    placeholder: "9000 4500 560 560 560",
    maxLength: 6000,
  },
};

const portOptions: { value: OutputPort; label: string; minCh: number }[] = [
  { value: "Front", label: "Front L/R", minCh: 2 },
  { value: "Rear", label: "Rear L/R", minCh: 6 },
  { value: "Center", label: "Center / Sub", minCh: 6 },
  { value: "Side", label: "Side L/R", minCh: 8 },
];

const native = isTauriRuntime();

const iconGlows = new WeakMap<SVGSVGElement, Animation>();
function glowButtonIcon(event: React.MouseEvent<HTMLElement>) {
  const button =
    event.target instanceof Element ? event.target.closest<HTMLButtonElement>("button") : null;
  if (
    !button ||
    button.disabled ||
    matchMedia("(prefers-reduced-motion: reduce)").matches ||
    matchMedia("(forced-colors: active)").matches
  ) {
    return;
  }
  const glyph = button.querySelector<SVGSVGElement>("svg:not(.ir-key-marker)");
  if (!glyph) return;
  iconGlows.get(glyph)?.cancel();
  const peak =
    "drop-shadow(0 0 3px rgb(255 255 255 / .95)) drop-shadow(0 0 10px rgb(255 255 255 / .65))";
  iconGlows.set(
    glyph,
    glyph.animate(
      [
        {
          filter:
            "drop-shadow(0 0 3px rgb(255 255 255 / .7)) drop-shadow(0 0 9px rgb(255 255 255 / .4))",
          transform: "scale(1)",
        },
        { filter: peak, transform: "scale(1.06)", offset: 0.22 },
        { filter: peak, transform: "scale(1.03)", offset: 0.4 },
        {
          filter:
            "drop-shadow(0 0 3px rgb(255 255 255 / 0)) drop-shadow(0 0 10px rgb(255 255 255 / 0))",
          transform: "scale(1)",
        },
      ],
      { duration: 440, easing: "cubic-bezier(.4,0,.2,1)" }
    )
  );
}

function IconButton({
  label,
  children,
  ...props
}: { label: string; children: ReactNode } & React.ButtonHTMLAttributes<HTMLButtonElement>) {
  return (
    <button type="button" className="ir-icon-button" aria-label={label} title={label} {...props}>
      {children}
    </button>
  );
}

function Sheet({
  title,
  children,
  onClose,
  closing,
  onExited,
}: {
  title: string;
  children: ReactNode;
  onClose: () => void;
  closing: boolean;
  onExited: () => void;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const opener = useRef(
    typeof document === "undefined" ? null : (document.activeElement as HTMLElement | null)
  );
  const titleId = useId();
  const closeRef = useRef(onClose);
  const motion = useRef<Animation | null>(null);
  closeRef.current = onClose;

  useEffect(() => {
    const dialog = ref.current;
    if (!dialog) return;
    const host = dialog.closest(".ir-panel");
    dialog.showModal();
    if (!matchMedia("(prefers-reduced-motion: reduce)").matches) {
      motion.current = dialog.animate(
        [
          { opacity: 0, transform: "translateY(10px) scale(.985)" },
          { opacity: 1, transform: "none" },
        ],
        { duration: 200, easing: "cubic-bezier(.16,1,.3,1)" }
      );
    }
    const onCancel = (event: Event) => {
      event.preventDefault();
      closeRef.current();
    };
    dialog.addEventListener("cancel", onCancel);
    return () => {
      dialog.removeEventListener("cancel", onCancel);
      motion.current?.cancel();
      dialog.close();
      queueMicrotask(() => {
        const target =
          opener.current?.isConnected && opener.current.checkVisibility()
            ? opener.current
            : host?.querySelector<HTMLElement>(".ir-menu-anchor > button");
        target?.focus({ preventScroll: true });
      });
    };
  }, []);

  useEffect(() => {
    if (!closing || !ref.current) return;
    const dialog = ref.current;
    const current = getComputedStyle(dialog);
    const start = { opacity: current.opacity, transform: current.transform };
    motion.current?.cancel();
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
      onExited();
      return;
    }
    const animation = dialog.animate(
      [start, { opacity: 0, transform: "translateY(6px) scale(.985)" }],
      { duration: 130, easing: "cubic-bezier(.4,0,1,1)", fill: "forwards" }
    );
    motion.current = animation;
    animation.onfinish = onExited;
    return () => animation.cancel();
  }, [closing, onExited]);

  return (
    <dialog
      ref={ref}
      className="ir-sheet"
      {...({ closedby: "any" } as Record<string, string>)}
      data-closing={closing}
      aria-labelledby={titleId}
      onClick={(event) => {
        if ("closedBy" in HTMLDialogElement.prototype) return;
        const rect = event.currentTarget.getBoundingClientRect();
        if (
          event.target === event.currentTarget &&
          (event.clientX < rect.left ||
            event.clientX > rect.right ||
            event.clientY < rect.top ||
            event.clientY > rect.bottom)
        ) {
          onClose();
        }
      }}
    >
      <div className="ir-sheet-heading">
        <h2 id={titleId}>{title}</h2>
        <IconButton label="Close" onClick={onClose}>
          <X />
        </IconButton>
      </div>
      <div className="ir-sheet-content">{children}</div>
    </dialog>
  );
}

function AboutContent() {
  return (
    <div className="ir-about">
      <div className="ir-about-hero">
        <img src={infrareditIcon} alt="" width="48" height="48" className="ir-about-icon" />
        <div className="ir-about-brand">
          <strong>INFRAREDit</strong>
          <span>{APP_VERSION}</span>
        </div>
      </div>

      <dl className="ir-about-rows">
        <div className="ir-about-row">
          <dt>Version</dt>
          <dd>{APP_VERSION}</dd>
        </div>
        <div className="ir-about-row">
          <dt>Author</dt>
          <dd>jokwa135</dd>
        </div>
        <div className="ir-about-row">
          <dt>License</dt>
          <dd>MIT</dd>
        </div>
        <div className="ir-about-row">
          <dt>Source</dt>
          <dd>
            <button
              type="button"
              className="ir-link-btn"
              onClick={() => openExternalUrl(GITHUB_URL)}
            >
              github.com/jokwa135/infraredit
            </button>
          </dd>
        </div>
      </dl>

      <div className="ir-about-cta">
        <button
          type="button"
          className="ir-pill-btn"
          onClick={() => openExternalUrl(GITHUB_URL)}
        >
          <StarGlyph className="ir-star-icon" />
          <span>Star on GitHub</span>
        </button>
        <button
          type="button"
          className="ir-pill-btn"
          onClick={() => openExternalUrl(COFFEE_URL)}
        >
          <CoffeeGlyph className="ir-coffee-icon" />
          <span>Buy Me a Coffee</span>
        </button>
      </div>
    </div>
  );
}

function DeviceForm({ device, onClose }: { device?: Appliance; onClose: () => void }) {
  const { addAppliance, updateAppliance, settings } = useApp();
  const [name, setName] = useState(device ? deviceName(device) : "");
  const [category, setCategory] = useState<Category>(device?.category ?? "TV");
  const [brand, setBrand] = useState(device?.brand ?? "");
  const [model, setModel] = useState(device?.model ?? "");
  const [protocol, setProtocol] = useState<Protocol>(device?.protocol ?? settings.protocol);

  return (
    <form
      className="ir-form"
      onSubmit={(event) => {
        event.preventDefault();
        if (!name.trim()) return;
        if (device) {
          updateAppliance(device.id, {
            name: name.trim(),
            category,
            brand: brand.trim(),
            model: model.trim(),
            protocol,
          });
        } else {
          addAppliance({
            name: name.trim(),
            category,
            brand: brand.trim(),
            model: model.trim(),
            protocol,
            room: "",
            withCommonButtons: true,
          });
        }
        onClose();
      }}
    >
      <label>
        Name
        <input
          required
          maxLength={80}
          autoFocus
          placeholder="Living Room TV"
          value={name}
          onChange={(event) => setName(event.target.value)}
        />
      </label>
      <div className="ir-field">
        <span>Category</span>
        <GlassSelect
          label="Category"
          value={category}
          onChange={(value) => setCategory(value as Category)}
          options={(Object.keys(categoryMeta) as Category[]).map((item) => ({
            value: item,
            label: categoryMeta[item].label,
            category: item,
          }))}
        />
      </div>
      <div className="ir-field">
        <span>Protocol</span>
        <GlassSelect
          label="Protocol"
          value={protocol}
          onChange={(value) => setProtocol(value as Protocol)}
          options={protocolOptions}
        />
      </div>
      <details className="ir-details">
        <summary>Details</summary>
        <div className="ir-form">
          <label>
            Brand
            <input maxLength={80} value={brand} onChange={(e) => setBrand(e.target.value)} />
          </label>
          <label>
            Model
            <input maxLength={80} value={model} onChange={(e) => setModel(e.target.value)} />
          </label>
        </div>
      </details>
      <div className="ir-actions">
        <button type="button" className="ir-secondary" onClick={onClose}>
          Cancel
        </button>
        <button className="ir-primary" disabled={!name.trim()}>
          {device ? "Save" : "Add"}
        </button>
      </div>
    </form>
  );
}

function AddRemote({ onClose }: { onClose: () => void }) {
  const { importSample, appliances } = useApp();
  const [tab, setTab] = useState<"presets" | "custom">("presets");
  const tabId = useId();
  const [query, setQuery] = useState("");
  const results = sampleRemotes.filter((item) =>
    `${item.brand} ${item.name} ${item.category} ${item.protocol}`
      .toLowerCase()
      .includes(query.toLowerCase().trim())
  );

  return (
    <>
      <div
        className="ir-segmented"
        role="tablist"
        aria-label="Add remote"
        onKeyDown={(event) => {
          if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
          event.preventDefault();
          const next =
            event.key === "Home"
              ? "presets"
              : event.key === "End"
                ? "custom"
                : tab === "presets"
                  ? "custom"
                  : "presets";
          setTab(next);
          event.currentTarget.querySelector<HTMLButtonElement>(`[data-tab="${next}"]`)?.focus();
        }}
      >
        <button
          type="button"
          role="tab"
          id={`${tabId}-presets`}
          data-tab="presets"
          aria-controls={`${tabId}-panel`}
          tabIndex={tab === "presets" ? 0 : -1}
          aria-selected={tab === "presets"}
          onClick={() => setTab("presets")}
        >
          Presets
        </button>
        <button
          type="button"
          role="tab"
          id={`${tabId}-custom`}
          data-tab="custom"
          aria-controls={`${tabId}-panel`}
          tabIndex={tab === "custom" ? 0 : -1}
          aria-selected={tab === "custom"}
          onClick={() => setTab("custom")}
        >
          Custom
        </button>
      </div>
      <div role="tabpanel" id={`${tabId}-panel`} aria-labelledby={`${tabId}-${tab}`}>
        {tab === "custom" ? (
          <DeviceForm onClose={onClose} />
        ) : (
          <div className="ir-preset-panel">
            <label className="ir-search">
              <Search />
              <input
                autoFocus
                aria-label="Search"
                placeholder="Search"
                value={query}
                onChange={(event) => setQuery(event.target.value)}
              />
            </label>
            <div className="ir-presets">
              {results.map((sample) => {
                const installed = appliances.some((item) => item.sampleId === sample.id);
                return (
                  <button
                    type="button"
                    key={sample.id}
                    className="ir-preset"
                    onClick={() => {
                      importSample(sample);
                      onClose();
                    }}
                  >
                    <span className="ir-device-symbol">
                      <CategoryGlyph category={sample.category} />
                    </span>
                    <span>
                      <strong>{sample.name}</strong>
                      <small>{protocolLabels[sample.protocol]}</small>
                    </span>
                    {installed ? <Check aria-label="Added" /> : <Plus />}
                  </button>
                );
              })}
            </div>
            {results.length === 0 && <p className="ir-empty-small">No matches</p>}
          </div>
        )}
      </div>
    </>
  );
}

function ButtonForm({
  device,
  button,
  onClose,
}: {
  device: Appliance;
  button?: IRButton;
  onClose: () => void;
}) {
  const { addButton, updateButton, deleteButton } = useApp();
  const [name, setName] = useState(button?.name ?? "");
  const [icon, setIcon] = useState<ButtonIcon>(button?.icon ?? "power");
  const [code, setCode] = useState(button?.code ?? "");
  const [protocol, setProtocol] = useState<Protocol>(button?.protocol ?? device.protocol);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [inputs, setInputs] = useState<CaptureInput[]>([]);
  const [input, setInput] = useState("");
  const [listening, setListening] = useState(false);
  const [captureBadge, setCaptureBadge] = useState<{ ok: boolean; text: string } | null>(null);

  useEffect(() => {
    if (!native) return;
    let live = true;
    listCaptureInputs()
      .then((list) => {
        if (!live) return;
        setInputs(list);
        setInput((current) => current || (list.find((item) => item.isDefault) ?? list[0])?.name || "");
      })
      .catch((error) => {
        if (live) setCaptureBadge({ ok: false, text: String(error) });
      });
    return () => {
      live = false;
    };
  }, []);

  const listen = async () => {
    setListening(true);
    setCaptureBadge({ ok: true, text: "Listening…" });
    try {
      const signal = await captureIr(input, 4);
      setProtocol(signal.protocol);
      setCode(signal.code);
      setCaptureBadge({ ok: true, text: signal.summary });
    } catch (error) {
      setCaptureBadge({ ok: false, text: String(error) });
    } finally {
      setListening(false);
    }
  };

  const rule = codeRules[protocol];
  const trimmedCode = code.trim();
  const validCode = rule.pattern.test(trimmedCode);

  return (
    <form
      className="ir-form"
      onSubmit={(event) => {
        event.preventDefault();
        if (!name.trim() || (trimmedCode && !validCode)) return;
        const normalized =
          protocol === "RAW" ? trimmedCode.toUpperCase() : trimmedCode.toUpperCase();
        const payload = {
          name: name.trim(),
          icon,
          code: normalized,
          protocol,
          mapped: Boolean(normalized),
        };
        if (button) updateButton(device.id, button.id, payload);
        else addButton(device.id, payload);
        onClose();
      }}
    >
      <label>
        Name
        <input
          autoFocus
          required
          maxLength={50}
          placeholder="Power"
          value={name}
          onChange={(event) => setName(event.target.value)}
        />
      </label>

      <details className="ir-details ir-choose-icon">
        <summary>
          <ButtonGlyph icon={icon} />
          Icon
        </summary>
        <fieldset className="ir-icon-picker">
          <legend className="ir-sr-only">Icon</legend>
          {(Object.keys(buttonIcons) as ButtonIcon[]).map((item) => (
            <button
              key={item}
              type="button"
              aria-label={item.replace(/-/g, " ")}
              aria-pressed={icon === item}
              onClick={() => setIcon(item)}
            >
              <ButtonGlyph icon={item} />
            </button>
          ))}
        </fieldset>
      </details>

      <div className="ir-field">
        <span>Protocol</span>
        <GlassSelect
          label="Protocol"
          value={protocol}
          onChange={(value) => setProtocol(value as Protocol)}
          options={protocolOptions}
        />
      </div>

      <label>
        Code
        <input
          placeholder={rule.placeholder}
          maxLength={rule.maxLength}
          className="ir-code-input"
          value={code}
          onChange={(event) => setCode(event.target.value)}
          aria-invalid={Boolean(trimmedCode && !validCode)}
        />
      </label>

      {native && (
        <div className="ir-capture-block">
          <div className="ir-field">
            <span>Capture Input</span>
            <GlassSelect
              label="Capture Input"
              value={input}
              onChange={setInput}
              options={
                inputs.length
                  ? inputs.map((item) => ({
                      value: item.name,
                      label: item.name,
                      detail: item.isDefault ? "Default" : undefined,
                    }))
                  : [{ value: "", label: "No input", disabled: true }]
              }
            />
          </div>
          <button
            type="button"
            className="ir-secondary"
            disabled={listening || !input}
            onClick={() => void listen()}
          >
            {listening ? "Listening…" : "Capture IR"}
          </button>
          {captureBadge && (
            <div
              role={captureBadge.ok ? "status" : "alert"}
              className={captureBadge.ok ? "ir-status-chip" : "ir-error"}
            >
              {captureBadge.text}
            </div>
          )}
        </div>
      )}

      {confirmDelete ? (
        <div className="ir-confirm">
          <div className="ir-actions">
            <button type="button" className="ir-secondary" onClick={() => setConfirmDelete(false)}>
              Keep
            </button>
            <button
              type="button"
              className="ir-danger"
              onClick={() => {
                if (button) deleteButton(device.id, button.id);
                onClose();
              }}
            >
              Delete
            </button>
          </div>
        </div>
      ) : (
        <div className="ir-actions">
          {button && (
            <IconButton label="Delete" onClick={() => setConfirmDelete(true)}>
              <Trash2 />
            </IconButton>
          )}
          <button type="button" className="ir-secondary" onClick={onClose}>
            Cancel
          </button>
          <button className="ir-primary" disabled={!name.trim() || Boolean(trimmedCode && !validCode)}>
            Save
          </button>
        </div>
      )}
    </form>
  );
}

function SettingsPanel({ initialTab = "output" }: { initialTab?: SettingsTab }) {
  const {
    settings,
    updateSettings,
    audio,
    outputs,
    audioBusy,
    connectOutput,
    armOutput,
    testOutput,
    pending,
    refreshOutputs,
    hardwareError,
    appliances,
    importAppliances,
    resetData,
  } = useApp();
  const [tab, setTab] = useState<SettingsTab>(initialTab);
  const [libraryNotice, setLibraryNotice] = useState<{ ok: boolean; text: string } | null>(null);
  const [confirmReset, setConfirmReset] = useState(false);
  const irInputRef = useRef<HTMLInputElement>(null);
  const jsonInputRef = useRef<HTMLInputElement>(null);

  const selectedOutput = outputs.find(
    (o) => o.id === (audio?.output?.id ?? settings.audioDevice) || o.name === settings.audioDevice
  );
  const channels = selectedOutput?.channels ?? audio?.output?.channels ?? 2;
  const hardware = audio?.output?.hardware;

  const handleExport = () => {
    const content = exportRemotesJson(appliances);
    const blob = new Blob([content], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = "infraredit-remotes.json";
    a.click();
    URL.revokeObjectURL(url);
    setLibraryNotice({ ok: true, text: `Exported ${appliances.length}` });
  };

  const handleFile = async (event: ChangeEvent<HTMLInputElement>, kind: "ir" | "json") => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    try {
      const text = await file.text();
      if (kind === "ir") {
        const remote = parseFlipperIr(text, file.name);
        importAppliances([remote]);
        setLibraryNotice({ ok: true, text: `${remote.name} (${remote.buttons.length})` });
      } else {
        const remotes = importRemotesJson(text);
        importAppliances(remotes);
        setLibraryNotice({ ok: true, text: `Imported ${remotes.length}` });
      }
    } catch (error) {
      setLibraryNotice({
        ok: false,
        text: error instanceof Error ? error.message : String(error),
      });
    }
  };

  return (
    <div className="ir-form">
      <div className="ir-segmented" role="tablist" aria-label="Settings">
        {(
          [
            ["output", "Output"],
            ["library", "Library"],
            ["about", "About"],
          ] as const
        ).map(([key, label]) => (
          <button
            key={key}
            type="button"
            role="tab"
            aria-selected={tab === key}
            onClick={() => setTab(key)}
          >
            {label}
          </button>
        ))}
      </div>

      {tab === "output" && (
        <div className="ir-form">
          {hardwareError && (
            <div role="alert" className="ir-error-banner">
              {hardwareError}
            </div>
          )}

          <div className="ir-field">
            <span>Device</span>
            <div className="ir-inline-row">
              <GlassSelect
                className="ir-flex-1"
                label="Device"
                value={audio?.output?.id ?? settings.audioDevice}
                disabled={!native || audioBusy}
                onChange={(name) => {
                  if (name) void connectOutput(name, settings.port);
                }}
                options={[
                  { value: "", label: native ? "Select output" : "Preview" },
                  ...outputs.map((output) => ({
                    value: output.id,
                    label: output.name,
                    detail: output.issue || `${output.sampleRate / 1000} kHz · ${output.channels}ch`,
                  })),
                ]}
              />
              <IconButton
                label="Refresh"
                disabled={!native || audioBusy}
                onClick={() => void refreshOutputs()}
              >
                <Refresh />
              </IconButton>
            </div>
          </div>

          <div className="ir-field">
            <span>Port</span>
            <GlassSelect
              label="Port"
              value={settings.port}
              disabled={!native || audioBusy}
              onChange={(value) => {
                const port = value as OutputPort;
                updateSettings({ port });
                if (audio?.output?.id || settings.audioDevice) {
                  void connectOutput(audio?.output?.id || settings.audioDevice, port);
                }
              }}
              options={portOptions.map((p) => ({
                value: p.value,
                label: p.label,
                disabled: Boolean(selectedOutput) && channels < p.minCh,
                detail:
                  selectedOutput && channels < p.minCh ? `${p.minCh}ch required` : undefined,
              }))}
            />
          </div>

          <div className="ir-toggle-list">
            <label className="ir-toggle-row">
              <span>Arm Output</span>
              <span className="ir-switch-wrap">
                <input
                  type="checkbox"
                  checked={Boolean(audio?.armed)}
                  disabled={!native || audioBusy || !audio?.output || Boolean(audio.error)}
                  onChange={(event) => void armOutput(event.target.checked)}
                />
                <span className="ir-switch" />
              </span>
            </label>

            <label className="ir-toggle-row">
              <span>
                Single LED
                {audio?.output?.fastRate ? ` · ${audio.output.fastRate / 1000} kHz` : ""}
              </span>
              <span className="ir-switch-wrap">
                <input
                  type="checkbox"
                  checked={settings.singleLed}
                  disabled={!native || audioBusy || audio?.playing}
                  onChange={(event) => updateSettings({ singleLed: event.target.checked })}
                />
                <span className="ir-switch" />
              </span>
            </label>

            {hardware?.hardwareVolume && (
              <label className="ir-toggle-row">
                <span>Max Gain</span>
                <span className="ir-switch-wrap">
                  <input
                    type="checkbox"
                    checked={settings.fullHardwareGain}
                    disabled={!native || audioBusy || audio?.playing}
                    onChange={(event) => updateSettings({ fullHardwareGain: event.target.checked })}
                  />
                  <span className="ir-switch" />
                </span>
              </label>
            )}
          </div>

          <div className="ir-field">
            <span>Probe</span>
            <div className="ir-probe-row">
              {(
                [
                  ["Opposite", "Pulse", 150],
                  ["LeftOnly", "Left", 600],
                  ["RightOnly", "Right", 600],
                ] as const
              ).map(([drive, label, ms]) => (
                <button
                  key={drive}
                  type="button"
                  className="ir-secondary"
                  disabled={!native || audioBusy || pending || !audio?.armed || audio.playing}
                  onClick={() => void testOutput(drive, ms)}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>

          <details className="ir-details">
            <summary>Tuning</summary>
            <div className="ir-form">
              <div className="ir-field">
                <span>Level</span>
                <GlassSelect
                  label="Level"
                  value={String(settings.outputLevel)}
                  onChange={(value) => updateSettings({ outputLevel: Number(value) })}
                  options={[0.05, 0.1, 0.25, 0.5, 0.75, 1.0].map((v) => ({
                    value: String(v),
                    label: `${Math.round(v * 100)}%`,
                  }))}
                />
              </div>
              <div className="ir-field">
                <span>Gap</span>
                <GlassSelect
                  label="Gap"
                  value={String(settings.gapMs)}
                  onChange={(value) => updateSettings({ gapMs: Number(value) })}
                  options={[80, 120, 200, 400, 600, 1000].map((v) => ({
                    value: String(v),
                    label: `${v} ms`,
                  }))}
                />
              </div>
              <div className="ir-field">
                <span>Timeout</span>
                <GlassSelect
                  label="Timeout"
                  value={String(settings.maxDurationSec)}
                  onChange={(value) => updateSettings({ maxDurationSec: Number(value) })}
                  options={[5, 10, 15, 30].map((v) => ({
                    value: String(v),
                    label: `${v} s`,
                  }))}
                />
              </div>
            </div>
          </details>
        </div>
      )}

      {tab === "library" && (
        <div className="ir-form">
          <input
            ref={irInputRef}
            type="file"
            accept=".ir,text/plain"
            className="ir-sr-only"
            onChange={(e) => void handleFile(e, "ir")}
          />
          <input
            ref={jsonInputRef}
            type="file"
            accept=".json,application/json"
            className="ir-sr-only"
            onChange={(e) => void handleFile(e, "json")}
          />

          <button
            type="button"
            className="ir-secondary"
            onClick={() => irInputRef.current?.click()}
          >
            Import Flipper .ir
          </button>
          <button
            type="button"
            className="ir-secondary"
            onClick={() => jsonInputRef.current?.click()}
          >
            Import JSON
          </button>
          <button type="button" className="ir-secondary" onClick={handleExport}>
            Export JSON
          </button>

          {libraryNotice && (
            <div className={libraryNotice.ok ? "ir-status-chip" : "ir-error"}>
              {libraryNotice.text}
            </div>
          )}

          {confirmReset ? (
            <div className="ir-confirm">
              <div className="ir-actions">
                <button
                  type="button"
                  className="ir-secondary"
                  onClick={() => setConfirmReset(false)}
                >
                  Cancel
                </button>
                <button
                  type="button"
                  className="ir-danger"
                  onClick={() => {
                    resetData();
                    setConfirmReset(false);
                    setLibraryNotice({ ok: true, text: "Defaults restored" });
                  }}
                >
                  Reset
                </button>
              </div>
            </div>
          ) : (
            <button
              type="button"
              className="ir-danger"
              onClick={() => setConfirmReset(true)}
            >
              Reset Library
            </button>
          )}
        </div>
      )}

      {tab === "about" && <AboutContent />}
    </div>
  );
}

function RemoteSurface({ embedded }: { embedded: boolean }) {
  const {
    appliances,
    selectedAppliance: device,
    selectAppliance,
    deleteAppliance,
    reorderButton,
    sending,
    sendButton,
    startBlast,
    stopBlast,
    blast,
    settings,
    audio,
    hardwareError,
    pending,
  } = useApp();

  const [view, setView] = useState<View>(null);
  const [settingsTab, setSettingsTab] = useState<SettingsTab>("output");
  const [closing, setClosing] = useState(false);
  const closeSheet = useCallback(() => setClosing(true), []);
  const pendingAction = useRef<(() => void) | null>(null);
  const exitSheet = useCallback(() => {
    setView(null);
    setClosing(false);
    pendingAction.current?.();
    pendingAction.current = null;
  }, []);

  const [editing, setEditing] = useState(false);
  const [buttonId, setButtonId] = useState<string>();
  const [lastButtonId, setLastButtonId] = useState<string>();
  const [repeat, setRepeat] = useState(false);
  const [repeating, setRepeating] = useState(false);
  const [pressed, setPressed] = useState<string>();
  const [menu, setMenu] = useState(false);

  const pressTimer = useRef<number | undefined>(undefined);
  const menuRef = useRef<HTMLDivElement>(null);
  const controlsRef = useRef<HTMLDivElement>(null);
  const controlMotion = useRef<Animation | null>(null);
  const previousDevice = useRef(device?.id);

  const activeButton = device?.buttons.find((item) => item.id === buttonId);
  const lastButton = device?.buttons.find((item) => item.id === lastButtonId);
  const running = repeating || Boolean(blast?.active) || pending;

  const title =
    view === "add"
      ? "Add Remote"
      : view === "edit"
        ? "Edit Remote"
        : view === "settings"
          ? "Settings"
          : view === "about"
            ? "About"
            : view === "button"
              ? activeButton
                ? "Edit Button"
                : "Add Button"
              : "Remove Remote";

  const sheetTitle = useRef(title);
  if (!closing) sheetTitle.current = title;

  useLayoutEffect(() => {
    if (previousDevice.current === device?.id) return;
    previousDevice.current = device?.id;
    const interrupted = controlMotion.current?.playState === "running";
    const current = controlsRef.current ? getComputedStyle(controlsRef.current) : null;
    const start =
      interrupted && current
        ? { opacity: current.opacity, transform: current.transform }
        : { opacity: ".65", transform: "translateY(5px)" };
    controlMotion.current?.cancel();
    if (controlsRef.current && !matchMedia("(prefers-reduced-motion: reduce)").matches) {
      controlMotion.current = controlsRef.current.animate(
        [start, { opacity: 1, transform: "none" }],
        { duration: 180, easing: "cubic-bezier(.16,1,.3,1)" }
      );
    }
  }, [device?.id]);

  useEffect(() => () => controlMotion.current?.cancel(), []);
  useEffect(() => () => window.clearTimeout(pressTimer.current), []);

  useEffect(() => {
    if (!menu) return;
    const dismiss = (event: PointerEvent) => {
      if (!menuRef.current?.contains(event.target as Node)) setMenu(false);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setMenu(false);
        menuRef.current?.querySelector<HTMLButtonElement>(":scope > button")?.focus();
      }
    };
    menuRef.current
      ?.querySelector<HTMLButtonElement>(".ir-menu button:not(:disabled)")
      ?.focus({ preventScroll: true });
    document.addEventListener("pointerdown", dismiss);
    document.addEventListener("keydown", escape);
    return () => {
      document.removeEventListener("pointerdown", dismiss);
      document.removeEventListener("keydown", escape);
    };
  }, [menu]);

  useEffect(() => {
    if (!running) return;
    const handleKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement;
      if (["INPUT", "SELECT", "TEXTAREA"].includes(target.tagName)) return;
      if (event.key === "Escape" || (event.code === "Space" && settings.spaceToStop)) {
        event.preventDefault();
        void stopBlast();
        setRepeating(false);
      }
    };
    window.addEventListener("keydown", handleKey);
    const timer =
      settings.maxDurationSec > 0
        ? window.setTimeout(() => {
            void stopBlast();
            setRepeating(false);
          }, Math.min(settings.maxDurationSec, 30) * 1000)
        : undefined;
    return () => {
      window.removeEventListener("keydown", handleKey);
      window.clearTimeout(timer);
    };
  }, [running, settings.maxDurationSec, settings.spaceToStop, stopBlast]);

  const stop = () => {
    if (blast?.active || pending || sending) void stopBlast();
    setRepeating(false);
  };

  const openButton = (button?: IRButton) => {
    stop();
    setButtonId(button?.id);
    setView("button");
  };

  const openSettings = (initialTab: SettingsTab = "output") => {
    stop();
    setSettingsTab(initialTab);
    setView("settings");
  };

  const activate = (button: IRButton) => {
    if (editing || !button.mapped || !button.code) {
      openButton(button);
      return;
    }
    setLastButtonId(button.id);
    window.clearTimeout(pressTimer.current);
    setPressed(button.id);
    pressTimer.current = window.setTimeout(() => setPressed(undefined), 230);
    if (!native) {
      setRepeating(repeat);
      return;
    }
    if (repeat && device) void startBlast(device.id, button.id);
    else if (device) void sendButton(device.id, button.id);
  };

  const remoteKey = (button: IRButton, className = "") => {
    const isStep = className.includes("ir-step-key");
    const glyph =
      isStep && (button.icon.startsWith("volume-") || button.icon.startsWith("temp-")) ? (
        button.icon.endsWith("-up") ? (
          <Plus />
        ) : (
          <Minus />
        )
      ) : (
        <ButtonGlyph icon={button.icon} />
      );

    return (
      <div key={button.id} className={`ir-key-cell ${className}`}>
        <button
          type="button"
          className={`ir-key ${className} ${
            pressed === button.id || sending?.buttonId === button.id ? "is-pressed" : ""
          } ${!button.mapped ? "is-unset" : ""}`}
          aria-label={editing ? `Edit ${button.name}` : button.name}
          onClick={() => activate(button)}
        >
          {className ? glyph : <span className="ir-key-icon">{glyph}</span>}
          <span className="ir-key-label">{button.name}</span>
          {editing && <Pencil className="ir-key-marker" />}
        </button>
        {editing && !isStep && device && (
          <div className="ir-reorder-bar">
            <button
              type="button"
              aria-label="Move back"
              onClick={(e) => {
                e.stopPropagation();
                reorderButton(device.id, button.id, -1);
              }}
            >
              <ArrowLeft />
            </button>
            <button
              type="button"
              aria-label="Move forward"
              onClick={(e) => {
                e.stopPropagation();
                reorderButton(device.id, button.id, 1);
              }}
            >
              <ArrowRight />
            </button>
          </div>
        )}
      </div>
    );
  };

  const pair = (up: ButtonIcon, down: ButtonIcon, label: string) => {
    const first = device?.buttons.find((item) => item.icon === up);
    const second = device?.buttons.find((item) => item.icon === down);
    if (!first || !second) return null;
    return (
      <div className="ir-stepper" key={label}>
        <span>{label}</span>
        <div>
          {remoteKey(first, "ir-step-key")}
          {remoteKey(second, "ir-step-key")}
        </div>
      </div>
    );
  };

  const pairs: [ButtonIcon, ButtonIcon, string][] = [
    ["volume-up", "volume-down", "Volume"],
    ["channel-up", "channel-down", "Channel"],
    ["temp-up", "temp-down", "Temp"],
  ];

  const pairedIds = new Set(
    pairs.flatMap(([up, down]) => {
      const first = device?.buttons.find((item) => item.icon === up);
      const second = device?.buttons.find((item) => item.icon === down);
      return first && second ? [first.id, second.id] : [];
    })
  );

  const topKeys =
    device?.buttons.filter((item) => ["power", "power-off", "input"].includes(item.icon)) ?? [];
  const otherKeys =
    device?.buttons.filter((item) => !topKeys.includes(item) && !pairedIds.has(item.id)) ?? [];

  const statusText = !native
    ? running
      ? `Repeating · ${lastButton?.name ?? ""}`
      : "Preview"
    : hardwareError
      ? hardwareError
      : pending
        ? "Sending"
        : running
          ? `Repeating · ${lastButton?.name ?? ""}`
          : audio?.playing
            ? `Sending · ${lastButton?.name ?? ""}`
            : audio?.armed
              ? `Armed · ${audio.port}`
              : "Disarmed";

  const modePill = !native ? "Preview" : audio?.armed ? "Armed" : "Disarmed";

  return (
    <section
      className={`ir-panel ${embedded ? "ir-embedded" : ""}`}
      aria-label="INFRAREDit"
      onClickCapture={glowButtonIcon}
    >
      {!embedded && (
        <header className="ir-header" data-tauri-drag-region>
          <div className="ir-brand">
            <img
              className="ir-brand-mark"
              src={infrareditIcon}
              alt=""
              width="24"
              height="24"
            />
            <span>INFRAREDit</span>
          </div>
          <div className="ir-header-actions">
            <span className={`ir-mode ${audio?.armed ? "is-armed" : ""}`}>{modePill}</span>
            {native && (
              <>
                <IconButton label="Minimize" onClick={() => windowAction("minimize")}>
                  <Minus />
                </IconButton>
                <IconButton label="Close" onClick={() => windowAction("close")}>
                  <X />
                </IconButton>
              </>
            )}
          </div>
        </header>
      )}

      <div className="ir-toolbar">
        <GlassSelect
          className="ir-device-select"
          label="Remote"
          value={device?.id ?? ""}
          disabled={!appliances.length}
          options={appliances.map((item) => ({
            value: item.id,
            label: deviceName(item),
            detail: protocolLabels[item.protocol],
            category: item.category,
          }))}
          onChange={(id) => {
            stop();
            selectAppliance(id);
            setEditing(false);
            setLastButtonId(undefined);
          }}
        />
        <IconButton
          label="Add Remote"
          onClick={() => {
            stop();
            setView("add");
          }}
        >
          <Plus />
        </IconButton>
        <div
          className="ir-menu-anchor"
          ref={menuRef}
          onBlur={(event) => {
            if (!event.currentTarget.contains(event.relatedTarget as Node)) setMenu(false);
          }}
          onKeyDown={(event) => {
            if (!menu || !["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
            event.preventDefault();
            const buttons = Array.from(
              event.currentTarget.querySelectorAll<HTMLButtonElement>(".ir-menu button:not(:disabled)")
            );
            const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
            buttons[
              event.key === "Home"
                ? 0
                : event.key === "End"
                  ? buttons.length - 1
                  : (index + (event.key === "ArrowDown" ? 1 : -1) + buttons.length) % buttons.length
            ]?.focus();
          }}
        >
          <IconButton label="Menu" aria-expanded={menu} onClick={() => setMenu(!menu)}>
            <MoreHorizontal />
          </IconButton>
          <div className="ir-menu" data-open={menu} aria-hidden={!menu} inert={!menu}>
            <button
              type="button"
              disabled={!device}
              onClick={() => {
                setMenu(false);
                stop();
                setEditing(!editing);
              }}
            >
              <Pencil />
              {editing ? "Done" : "Edit Buttons"}
            </button>
            <button
              type="button"
              disabled={!device}
              onClick={() => {
                setMenu(false);
                stop();
                setView("edit");
              }}
            >
              <Settings2 />
              Edit Remote
            </button>
            <button
              type="button"
              onClick={() => {
                setMenu(false);
                openSettings("output");
              }}
            >
              <Settings2 />
              Settings
            </button>
            <button
              type="button"
              onClick={() => {
                setMenu(false);
                stop();
                setView("about");
              }}
            >
              <StarGlyph />
              About
            </button>
            <button
              type="button"
              className="ir-menu-remove"
              disabled={!device}
              onClick={() => {
                setMenu(false);
                stop();
                setView("remove");
              }}
            >
              <Trash2 />
              Remove Remote
            </button>
          </div>
        </div>
      </div>

      <div className="ir-controls" ref={controlsRef} data-device={device?.id}>
        {device ? (
          <>
            <div className="ir-device-heading">
              <span>{protocolLabels[device.protocol]}</span>
              <button
                type="button"
                className={`ir-edit-toggle ${editing ? "is-active" : ""}`}
                onClick={() => {
                  stop();
                  setEditing(!editing);
                }}
              >
                {editing ? <Check /> : <Pencil />}
                {editing ? "Done" : "Edit"}
              </button>
            </div>
            {topKeys.length > 0 && (
              <div className="ir-top-keys">
                {topKeys.map((button) =>
                  remoteKey(button, button.icon.startsWith("power") ? "ir-power" : "")
                )}
              </div>
            )}
            {pairedIds.size > 0 && (
              <div className="ir-steppers">
                {pairs.map(([up, down, label]) => pair(up, down, label))}
              </div>
            )}
            <div className="ir-key-grid">
              {otherKeys.map((button) => remoteKey(button))}
              {editing && (
                <button
                  type="button"
                  className="ir-key ir-add-key"
                  onClick={() => openButton()}
                >
                  <Plus />
                  <span>Add</span>
                </button>
              )}
            </div>
            {device.buttons.length === 0 && !editing && (
              <div className="ir-empty">
                <button type="button" className="ir-secondary" onClick={() => openButton()}>
                  <Plus />
                  Add Button
                </button>
              </div>
            )}
            <div className="ir-bottom-row">
              <label className="ir-repeat">
                <input
                  type="checkbox"
                  checked={repeat}
                  onChange={(event) => {
                    stop();
                    setRepeat(event.target.checked);
                  }}
                />
                <span className="ir-switch" />
                Repeat
              </label>
              {running ? (
                <button type="button" className="ir-stop" onClick={stop}>
                  <Square />
                  Stop
                </button>
              ) : (
                <button type="button" className="ir-text-button" onClick={() => openButton()}>
                  <Plus />
                  Add Button
                </button>
              )}
            </div>
          </>
        ) : (
          <div className="ir-empty">
            <img className="ir-empty-brand" src={infrareditIcon} alt="" width="56" height="56" />
            <button type="button" className="ir-primary" onClick={() => setView("add")}>
              <Plus />
              Add Remote
            </button>
          </div>
        )}
      </div>

      <footer className="ir-footer">
        <span
          role="status"
          aria-live="polite"
          className={hardwareError ? "is-error" : audio?.armed ? "is-armed" : ""}
          title={statusText}
        >
          {statusText}
        </span>
        <IconButton label="Settings" onClick={() => openSettings("output")}>
          <Settings2 />
        </IconButton>
      </footer>

      {view && (
        <Sheet
          title={sheetTitle.current}
          onClose={closeSheet}
          closing={closing}
          onExited={exitSheet}
        >
          {view === "add" && <AddRemote onClose={closeSheet} />}
          {view === "edit" && device && <DeviceForm device={device} onClose={closeSheet} />}
          {view === "settings" && <SettingsPanel initialTab={settingsTab} />}
          {view === "about" && <AboutContent />}
          {view === "button" && device && (
            <ButtonForm device={device} button={activeButton} onClose={closeSheet} />
          )}
          {view === "remove" && device && (
            <>
              <p className="ir-remove-copy">{deviceName(device)}</p>
              <div className="ir-actions">
                <button type="button" className="ir-secondary" onClick={closeSheet}>
                  Cancel
                </button>
                <button
                  type="button"
                  className="ir-danger"
                  onClick={() => {
                    pendingAction.current = () => {
                      deleteAppliance(device.id);
                      setEditing(false);
                    };
                    closeSheet();
                  }}
                >
                  Remove
                </button>
              </div>
            </>
          )}
        </Sheet>
      )}
    </section>
  );
}

export default function InfrareditPanel({ embedded = false }: { embedded?: boolean }) {
  return (
    <AppProvider>
      <RemoteSurface embedded={embedded} />
    </AppProvider>
  );
}
