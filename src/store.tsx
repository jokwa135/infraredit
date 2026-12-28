import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  categoryMeta,
  commonButtonSets,
  defaultSettings,
  initialAppliances,
  sampleRemotes,
} from "./data";
import {
  transmitIr,
  stopIrBlast,
  getAudioStatus,
  listAudioOutputs,
  useAudioOutput,
  setAudioArmed,
  testIrOutput,
  syncIsleitState,
  isTauriRuntime,
  type AudioOutput,
  type AudioStatus,
  type TestDrive,
} from "./lib/tauri";
import type {
  Appliance,
  BlastState,
  ButtonIcon,
  Category,
  IRButton,
  OutputPort,
  Protocol,
  SampleRemote,
  Settings,
} from "./types";

const STORAGE_KEY = "infraredit.studio.v1";
const LEGACY_KEYS = ["wavebeam.ir-studio.v2", "wavebeam.ir-studio.v1"];

interface Persisted {
  appliances: Appliance[];
  settings: Settings;
}

const uid = (prefix: string) =>
  `${prefix}-${Math.random().toString(36).slice(2, 8)}${Date.now().toString(36).slice(-3)}`;

const migratePort = (port: unknown): OutputPort => {
  if (port === "Front" || port === "Rear" || port === "Center" || port === "Side") return port;
  if (port === "Black") return "Rear";
  if (port === "Orange") return "Center";
  if (port === "Blue") return "Side";
  return "Front";
};

const fixSamsung = (appliances: Appliance[]): Appliance[] =>
  appliances.map((appliance) => ({
    ...appliance,
    protocol:
      appliance.protocol === "NEC" && appliance.buttons.some((b) => /^E0E0/i.test(b.code))
        ? "Samsung"
        : appliance.protocol,
    buttons: appliance.buttons.map((b) =>
      b.protocol === "NEC" && /^E0E0/i.test(b.code) ? { ...b, protocol: "Samsung" as const } : b
    ),
  }));

const readPersisted = (): Persisted => {
  if (typeof window === "undefined") {
    return { appliances: initialAppliances, settings: defaultSettings };
  }
  const keys = [STORAGE_KEY, ...LEGACY_KEYS];
  for (const key of keys) {
    try {
      const raw = window.localStorage.getItem(key);
      if (!raw) continue;
      const parsed = JSON.parse(raw) as Partial<Persisted>;
      if (Array.isArray(parsed.appliances) && parsed.appliances.length > 0) {
        const mergedSettings: Settings = {
          ...defaultSettings,
          ...(parsed.settings ?? {}),
          port: migratePort((parsed.settings as { port?: unknown } | undefined)?.port),
        };
        return {
          appliances: fixSamsung(parsed.appliances),
          settings: mergedSettings,
        };
      }
    } catch {
      // Corrupt entry falls through safely.
    }
  }
  return { appliances: initialAppliances, settings: defaultSettings };
};

const initial = readPersisted();

interface ApplianceInput {
  name: string;
  brand: string;
  model: string;
  room: string;
  category: Category;
  protocol: Protocol;
  withCommonButtons: boolean;
}

interface ButtonInput {
  name: string;
  icon: ButtonIcon;
  code: string;
  protocol: Protocol;
  mapped: boolean;
}

interface AppContextValue {
  appliances: Appliance[];
  selectedAppliance: Appliance | undefined;
  selectedId: string;
  settings: Settings;
  blast: BlastState | null;
  sending: { applianceId: string; buttonId: string } | null;
  selectAppliance: (id: string) => void;
  updateSettings: (patch: Partial<Settings>) => void;
  addAppliance: (input: ApplianceInput) => string;
  updateAppliance: (id: string, patch: Partial<Appliance>) => void;
  deleteAppliance: (id: string) => void;
  addButton: (applianceId: string, input: ButtonInput) => void;
  updateButton: (applianceId: string, buttonId: string, patch: Partial<IRButton>) => void;
  deleteButton: (applianceId: string, buttonId: string) => void;
  reorderButton: (applianceId: string, buttonId: string, delta: -1 | 1) => void;
  sendButton: (applianceId: string, buttonId: string) => Promise<void>;
  startBlast: (applianceId: string, buttonId: string) => Promise<void>;
  stopBlast: () => Promise<void>;
  audio: AudioStatus | null;
  outputs: AudioOutput[];
  hardwareError: string;
  pending: boolean;
  audioBusy: boolean;
  refreshOutputs: () => Promise<void>;
  connectOutput: (name: string, port?: OutputPort) => Promise<void>;
  testOutput: (drive?: TestDrive, durationMs?: number) => Promise<void>;
  armOutput: (confirmed: boolean) => Promise<void>;
  importSample: (sample: SampleRemote) => void;
  importAppliances: (remotes: Appliance[]) => void;
  resetData: () => void;
}

const AppContext = createContext<AppContextValue | null>(null);

export function AppProvider({ children }: { children: ReactNode }) {
  const [appliances, setAppliances] = useState<Appliance[]>(initial.appliances);
  const [settings, setSettings] = useState<Settings>(initial.settings);
  const [selectedId, setSelectedId] = useState<string>(initial.appliances[0]?.id ?? "");
  const [blast, setBlast] = useState<BlastState | null>(null);
  const [sending, setSending] = useState<{ applianceId: string; buttonId: string } | null>(null);
  const [audio, setAudio] = useState<AudioStatus | null>(null);
  const [outputs, setOutputs] = useState<AudioOutput[]>([]);
  const [hardwareError, setHardwareError] = useState("");
  const [pending, setPending] = useState(false);
  const [audioBusy, setAudioBusy] = useState(false);
  const operation = useRef(0);

  const selectedAppliance = useMemo(
    () => appliances.find((item) => item.id === selectedId) ?? appliances[0],
    [appliances, selectedId]
  );

  useEffect(() => {
    try {
      window.localStorage.setItem(STORAGE_KEY, JSON.stringify({ appliances, settings }));
    } catch {
      // Private storage fallback
    }
  }, [appliances, settings]);

  const reportFailure = useCallback((error: unknown) => {
    setHardwareError(error instanceof Error ? error.message : String(error));
    setBlast(null);
    setSending(null);
    setPending(false);
  }, []);

  const refreshOutputs = useCallback(async () => {
    if (!isTauriRuntime()) return;
    try {
      setOutputs(await listAudioOutputs());
    } catch (error) {
      reportFailure(error);
    }
  }, [reportFailure]);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let disposed = false;
    let timer: number | undefined;
    void refreshOutputs();
    void setAudioArmed(false).catch((error) => {
      if (!disposed) reportFailure(error);
    });
    const poll = async () => {
      try {
        const status = await getAudioStatus();
        if (disposed) return;
        setAudio(status);
        if (status.error) setHardwareError(status.error);
        setBlast((previous) =>
          previous
            ? {
                ...previous,
                active: status.playing && status.repeating,
                bursts: status.completedBursts,
                elapsedMs: Date.now() - previous.startedAt,
              }
            : null
        );
        if (!status.playing) setSending(null);
      } catch (error) {
        if (!disposed) reportFailure(error);
      }
      if (!disposed) timer = window.setTimeout(poll, 180);
    };
    void poll();
    return () => {
      disposed = true;
      window.clearTimeout(timer);
    };
  }, [refreshOutputs, reportFailure]);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    const stateLabel = audio?.error
      ? "Error"
      : audio?.playing
        ? audio.repeating
          ? "Repeating"
          : "Sending"
        : audio?.armed
          ? "Armed"
          : "Disarmed";
    syncIsleitState(selectedAppliance?.name ?? "No Remote", stateLabel);
  }, [selectedAppliance?.name, audio?.armed, audio?.playing, audio?.repeating, audio?.error]);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    const disarm = () => {
      void setAudioArmed(false).catch(() => {});
    };
    window.addEventListener("pagehide", disarm);
    return () => window.removeEventListener("pagehide", disarm);
  }, []);

  const connectOutput = useCallback(
    async (name: string, port: OutputPort = settings.port) => {
      ++operation.current;
      setPending(false);
      setBlast(null);
      setSending(null);
      setAudioBusy(true);
      setHardwareError("");
      try {
        const status = await useAudioOutput(name, port);
        setAudio(status);
        setSettings((previous) => ({
          ...previous,
          audioDevice: status.output?.id || name,
          port: status.port,
        }));
      } catch (error) {
        reportFailure(error);
      } finally {
        setAudioBusy(false);
      }
    },
    [settings.port, reportFailure]
  );

  const armOutput = useCallback(
    async (confirmed: boolean) => {
      ++operation.current;
      setPending(false);
      setBlast(null);
      setSending(null);
      setAudioBusy(true);
      setHardwareError("");
      try {
        const status = await setAudioArmed(confirmed);
        setAudio(status);
      } catch (error) {
        reportFailure(error);
      } finally {
        setAudioBusy(false);
      }
    },
    [reportFailure]
  );

  const testOutput = useCallback(
    async (drive: TestDrive = "Opposite", durationMs = 150) => {
      const token = ++operation.current;
      setPending(true);
      setBlast(null);
      setSending(null);
      setHardwareError("");
      try {
        const status = await testIrOutput(
          settings.carrierKhz,
          settings.outputLevel,
          settings.fullHardwareGain,
          drive,
          durationMs,
          settings.singleLed
        );
        if (token !== operation.current) return;
        setAudio(status);
      } catch (error) {
        if (token === operation.current) reportFailure(error);
      } finally {
        if (token === operation.current) setPending(false);
      }
    },
    [settings.carrierKhz, settings.outputLevel, settings.fullHardwareGain, settings.singleLed, reportFailure]
  );

  const dispatch = useCallback(
    async (applianceId: string, buttonId: string, repeat: boolean) => {
      const appliance = appliances.find((item) => item.id === applianceId);
      const button = appliance?.buttons.find((item) => item.id === buttonId);
      if (!appliance || !button || !button.mapped || !button.code) return;
      const token = ++operation.current;
      setBlast(null);
      setSending(null);
      setPending(true);
      setHardwareError("");
      try {
        const carrierKhz =
          button.protocol === "Sony SIRC"
            ? 40
            : button.protocol === "RC5"
              ? 36
              : appliance.frequency;
        const status = await transmitIr({
          code: button.code,
          protocol: button.protocol,
          carrierKhz,
          gapMs: settings.gapMs,
          repeat,
          maxDurationSec: settings.maxDurationSec,
          level: settings.outputLevel,
          fullHardwareGain: settings.fullHardwareGain,
          singleLed: settings.singleLed,
          label: `${appliance.name} · ${button.name}`,
        });
        if (token !== operation.current) return;
        if (!status.playing || status.error) {
          throw new Error(status.error || "Playback rejected");
        }
        setAudio(status);
        setSending({ applianceId, buttonId });
        if (repeat) {
          setBlast({
            applianceId,
            buttonId,
            active: true,
            startedAt: Date.now(),
            elapsedMs: 0,
            bursts: 0,
            gapMs: settings.gapMs,
            code: button.code,
          });
        }
      } catch (error) {
        if (token === operation.current) reportFailure(error);
      } finally {
        if (token === operation.current) setPending(false);
      }
    },
    [
      appliances,
      settings.gapMs,
      settings.maxDurationSec,
      settings.outputLevel,
      settings.fullHardwareGain,
      settings.singleLed,
      reportFailure,
    ]
  );

  const startBlast = useCallback(
    (applianceId: string, buttonId: string) => dispatch(applianceId, buttonId, true),
    [dispatch]
  );

  const sendButton = useCallback(
    (applianceId: string, buttonId: string) => dispatch(applianceId, buttonId, false),
    [dispatch]
  );

  const stopBlast = useCallback(async () => {
    ++operation.current;
    setPending(false);
    if (!isTauriRuntime()) {
      setBlast(null);
      setSending(null);
      return;
    }
    try {
      const status = await stopIrBlast();
      setAudio(status);
      setBlast(null);
      setSending(null);
    } catch (error) {
      reportFailure(error);
    }
  }, [reportFailure]);

  const selectAppliance = useCallback((id: string) => {
    setSelectedId(id);
  }, []);

  const updateSettings = useCallback((patch: Partial<Settings>) => {
    setSettings((prev) => ({ ...prev, ...patch }));
  }, []);

  const addAppliance = useCallback(
    (input: ApplianceInput) => {
      const id = uid("app");
      const meta = categoryMeta[input.category];
      const buttons: IRButton[] = input.withCommonButtons
        ? commonButtonSets[input.category].map((button) => ({
            id: uid("btn"),
            name: button.name,
            icon: button.icon,
            code: "",
            protocol: input.protocol,
            mapped: false,
          }))
        : [];
      const appliance: Appliance = {
        id,
        name: input.name,
        brand: input.brand || "",
        model: input.model,
        room: input.room,
        category: input.category,
        accent: meta.accent,
        protocol: input.protocol,
        frequency: settings.carrierKhz,
        buttons,
        createdAt: Date.now(),
      };
      setAppliances((prev) => [...prev, appliance]);
      setSelectedId(id);
      return id;
    },
    [settings.carrierKhz]
  );

  const updateAppliance = useCallback((id: string, patch: Partial<Appliance>) => {
    setAppliances((prev) =>
      prev.map((appliance) => (appliance.id === id ? { ...appliance, ...patch } : appliance))
    );
  }, []);

  const deleteAppliance = useCallback(
    (id: string) => {
      const fallback = appliances.find((appliance) => appliance.id !== id)?.id ?? "";
      setAppliances((prev) => prev.filter((appliance) => appliance.id !== id));
      setSelectedId((current) => (current === id ? fallback : current));
    },
    [appliances]
  );

  const addButton = useCallback((applianceId: string, input: ButtonInput) => {
    setAppliances((prev) =>
      prev.map((appliance) =>
        appliance.id === applianceId
          ? { ...appliance, buttons: [...appliance.buttons, { ...input, id: uid("btn") }] }
          : appliance
      )
    );
  }, []);

  const updateButton = useCallback(
    (applianceId: string, buttonId: string, patch: Partial<IRButton>) => {
      setAppliances((prev) =>
        prev.map((appliance) =>
          appliance.id === applianceId
            ? {
                ...appliance,
                buttons: appliance.buttons.map((button) =>
                  button.id === buttonId ? { ...button, ...patch } : button
                ),
              }
            : appliance
        )
      );
    },
    []
  );

  const deleteButton = useCallback((applianceId: string, buttonId: string) => {
    setAppliances((prev) =>
      prev.map((appliance) =>
        appliance.id === applianceId
          ? { ...appliance, buttons: appliance.buttons.filter((b) => b.id !== buttonId) }
          : appliance
      )
    );
  }, []);

  const reorderButton = useCallback((applianceId: string, buttonId: string, delta: -1 | 1) => {
    setAppliances((prev) =>
      prev.map((appliance) => {
        if (appliance.id !== applianceId) return appliance;
        const index = appliance.buttons.findIndex((b) => b.id === buttonId);
        const target = index + delta;
        if (index < 0 || target < 0 || target >= appliance.buttons.length) return appliance;
        const next = [...appliance.buttons];
        const [moved] = next.splice(index, 1);
        next.splice(target, 0, moved);
        return { ...appliance, buttons: next };
      })
    );
  }, []);

  const importSample = useCallback(
    (sample: SampleRemote) => {
      const existing = appliances.find((appliance) => appliance.sampleId === sample.id);
      if (existing) {
        setSelectedId(existing.id);
        return;
      }
      const id = uid("app");
      const appliance: Appliance = {
        id,
        name: sample.name,
        brand: sample.brand,
        model: sample.model,
        room: "",
        category: sample.category,
        accent: categoryMeta[sample.category].accent,
        protocol: sample.protocol,
        frequency: sample.frequency,
        buttons: sample.buttons.map((button) => ({
          id: uid("btn"),
          name: button.name,
          icon: button.icon,
          code: button.code,
          protocol: button.protocol ?? sample.protocol,
          mapped: true,
        })),
        sampleId: sample.id,
        createdAt: Date.now(),
      };
      setAppliances((prev) => [...prev, appliance]);
      setSelectedId(id);
    },
    [appliances]
  );

  const importAppliances = useCallback((remotes: Appliance[]) => {
    if (!remotes.length) return;
    setAppliances((prev) => [...prev, ...remotes]);
    setSelectedId(remotes[0].id);
  }, []);

  const resetData = useCallback(() => {
    setAppliances(initialAppliances);
    setSettings(defaultSettings);
    setSelectedId(initialAppliances[0]?.id ?? "");
    setBlast(null);
    setSending(null);
    try {
      window.localStorage.removeItem(STORAGE_KEY);
    } catch {
      // ignore
    }
  }, []);

  const value: AppContextValue = {
    audio,
    outputs,
    hardwareError,
    pending,
    audioBusy,
    refreshOutputs,
    connectOutput,
    armOutput,
    testOutput,
    appliances,
    selectedAppliance,
    selectedId: selectedAppliance?.id ?? "",
    settings,
    blast,
    sending,
    selectAppliance,
    updateSettings,
    addAppliance,
    updateAppliance,
    deleteAppliance,
    addButton,
    updateButton,
    deleteButton,
    reorderButton,
    sendButton,
    startBlast,
    stopBlast,
    importSample,
    importAppliances,
    resetData,
  };

  return <AppContext.Provider value={value}>{children}</AppContext.Provider>;
}

export function useApp() {
  const context = useContext(AppContext);
  if (!context) throw new Error("useApp must be used within AppProvider");
  return context;
}

export { sampleRemotes };
