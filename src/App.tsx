import { useLayoutEffect, useRef } from "react";
import InfrareditPanel from "./components/InfrareditPanel";
import { fitRemoteWindow, isTauriRuntime } from "./lib/tauri";

export default function App() {
  const stage = useRef<HTMLElement>(null);
  const native = isTauriRuntime();

  useLayoutEffect(() => {
    const panel = stage.current?.querySelector<HTMLElement>(".ir-panel");
    if (!native || !panel) return;
    let frame = 0;
    let previousHeight = 0;
    const fit = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        const height = Math.max(120, Math.min(panel.offsetHeight, screen.availHeight - 32));
        if (height === previousHeight) return;
        previousHeight = height;
        void fitRemoteWindow(height).catch((error) => {
          console.warn("[infraredit] could not fit native window", error);
        });
      });
    };
    const observer = new ResizeObserver(fit);
    observer.observe(panel);
    fit();
    return () => {
      observer.disconnect();
      cancelAnimationFrame(frame);
    };
  }, [native]);

  return (
    <main ref={stage} className={`ir-stage${native ? " ir-native" : ""}`}>
      <InfrareditPanel />
    </main>
  );
}
