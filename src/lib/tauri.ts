import type { OutputPort, Protocol } from "../types";

interface TauriInternals {
  invoke: <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
}

function tauri(): TauriInternals | null {
  if (typeof window === "undefined") return null;
  const candidate = (window as unknown as { __TAURI_INTERNALS__?: TauriInternals })
    .__TAURI_INTERNALS__;
  return candidate && typeof candidate.invoke === "function" ? candidate : null;
}

export function isTauriRuntime() {
  return Boolean(tauri());
}

export async function fitRemoteWindow(height: number) {
  const bridge = tauri();
  if (bridge) await bridge.invoke<void>("fit_remote_window", { height });
}

export interface AudioOutput {
  id: string;
  name: string;
  sampleRate: number;
  fastRate: number | null;
  channels: number;
  format: string;
  issue: string | null;
  supportedPorts: OutputPort[];
  hardware?: {
    channelDb: number[];
    muted: boolean | null;
    hardwareVolume: boolean;
    jacks: { channelMask: number; connected: boolean; presenceDetection: boolean }[];
    warnings: string[];
  };
}

export interface AudioStatus {
  output: AudioOutput | null;
  port: OutputPort;
  streamOpen: boolean;
  hardwareGainActive: boolean;
  nonzeroPerChannel: number[];
  armed: boolean;
  playing: boolean;
  repeating: boolean;
  completedBursts: number;
  callbackFrames: number;
  nonzeroSamples: number;
  error: string | null;
}

export interface Transmission {
  code: string;
  protocol: string;
  carrierKhz: number;
  gapMs: number;
  repeat: boolean;
  maxDurationSec: number;
  level: number;
  fullHardwareGain?: boolean;
  singleLed?: boolean;
  label?: string;
}

async function invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const bridge = tauri();
  if (!bridge) throw new Error("Preview mode");
  try {
    return await bridge.invoke<T>(command, args);
  } catch (error) {
    throw new Error(
      typeof error === "string"
        ? error
        : error instanceof Error
          ? error.message
          : String(error)
    );
  }
}

let controlQueue: Promise<unknown> = Promise.resolve();
function control<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const task = controlQueue.then(() => invoke<T>(command, args));
  controlQueue = task.catch(() => {});
  return task;
}

export function transmitIr(request: Transmission) {
  return control<AudioStatus>("transmit_ir", { request });
}

export function stopIrBlast() {
  return control<AudioStatus>("stop_blast");
}

export function getAudioStatus() {
  return control<AudioStatus>("audio_status");
}

export function listAudioOutputs() {
  return invoke<AudioOutput[]>("list_audio_outputs");
}

export function useAudioOutput(device: string, port: OutputPort = "Front") {
  return control<AudioStatus>("set_audio_output", { device, port });
}

export interface CaptureInput {
  name: string;
  isDefault: boolean;
}

export interface CapturedSignal {
  protocol: Protocol;
  code: string;
  rawCode: string;
  pulses: number;
  durationMs: number;
  strength: number;
  sampleRate: number;
  input: string;
  summary: string;
}

export function listCaptureInputs() {
  return invoke<CaptureInput[]>("list_capture_inputs");
}

export function captureIr(input: string, seconds = 4) {
  return invoke<CapturedSignal>("capture_ir", { input, seconds });
}

export type TestDrive = "Opposite" | "LeftOnly" | "RightOnly";

export function testIrOutput(
  carrierKhz: number,
  level: number,
  fullHardwareGain = false,
  drive: TestDrive = "Opposite",
  durationMs = 100,
  singleLed = false
) {
  return control<AudioStatus>("test_ir_output", {
    carrierKhz,
    level,
    fullHardwareGain,
    drive,
    durationMs,
    singleLed,
  });
}

export function setAudioArmed(confirmedIrOnly: boolean) {
  return control<AudioStatus>("set_audio_armed", { confirmedIrOnly });
}

export function syncIsleitState(remote: string, state: string) {
  const bridge = tauri();
  if (!bridge) return;
  void bridge.invoke("sync_isleit_state", { remote, state }).catch(() => {});
}

export function openExternalUrl(url: string) {
  const bridge = tauri();
  if (bridge) {
    void bridge.invoke("open_external_url", { url }).catch(() => {});
    return;
  }
  window.open(url, "_blank", "noopener,noreferrer");
}

type WindowAction = "minimize" | "toggle_maximize" | "close";

export function windowAction(action: WindowAction) {
  const bridge = tauri();
  if (!bridge) return false;
  const command =
    action === "minimize"
      ? "plugin:window|minimize"
      : action === "toggle_maximize"
        ? "plugin:window|toggle_maximize"
        : "plugin:window|close";
  void bridge.invoke(command, { label: "main" }).catch((error) => {
    console.warn("[infraredit] window command failed", error);
  });
  return true;
}
