import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { isTauriRuntime } from "../api/tauri";
import { extensionLower } from "../utils/format";

interface DropZoneRegistration {
  id: string;
  elementRef: RefObject<HTMLElement | null>;
  acceptExtensions?: string[];
  disabled?: boolean;
  onDrop: (paths: string[]) => void;
}

interface DragDropContextValue {
  hoveredZoneId: string | null;
  registerZone: (zone: DropZoneRegistration) => () => void;
}

const DragDropContext = createContext<DragDropContextValue>({
  hoveredZoneId: null,
  registerZone: () => () => {},
});

function pointHitsRect(x: number, y: number, rect: DOMRect): boolean {
  return x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom;
}

export function DragDropProvider({ children }: { children: ReactNode }) {
  const zonesRef = useRef<Map<string, DropZoneRegistration>>(new Map());
  const [hoveredZoneId, setHoveredZoneId] = useState<string | null>(null);

  const registerZone = useCallback((zone: DropZoneRegistration) => {
    zonesRef.current.set(zone.id, zone);
    return () => {
      zonesRef.current.delete(zone.id);
    };
  }, []);

  const resolveZone = useCallback(
    (
      position?: { x: number; y: number },
      paths?: string[],
    ): DropZoneRegistration | null => {
      const activeZones = Array.from(zonesRef.current.values()).filter((z) => {
        if (z.disabled || !z.elementRef.current) return false;
        const rect = z.elementRef.current.getBoundingClientRect();
        return rect.width > 0 && rect.height > 0;
      });
      if (activeZones.length === 0) return null;

      if (position) {
        const dpr = window.devicePixelRatio || 1;
        // Try logical coordinates first, then physical -> logical converted coordinates
        for (const zone of activeZones) {
          const rect = zone.elementRef.current?.getBoundingClientRect();
          if (!rect) continue;
          if (pointHitsRect(position.x, position.y, rect)) {
            return zone;
          }
        }
        if (dpr !== 1) {
          const lx = position.x / dpr;
          const ly = position.y / dpr;
          for (const zone of activeZones) {
            const rect = zone.elementRef.current?.getBoundingClientRect();
            if (!rect) continue;
            if (pointHitsRect(lx, ly, rect)) {
              return zone;
            }
          }
        }
      }

      if (activeZones.length === 1) {
        return activeZones[0] ?? null;
      }

      // Match by file extension when multiple drop zones exist in the current view
      if (paths && paths.length > 0) {
        const firstExt = extensionLower(paths[0] ?? "");
        if (firstExt) {
          const extMatched = activeZones.find((z) =>
            z.acceptExtensions?.some((ext) => ext.toLowerCase() === firstExt),
          );
          if (extMatched) return extMatched;
        }
      }

      return activeZones[0] ?? null;
    },
    [],
  );

  useEffect(() => {
    if (!isTauriRuntime()) return;

    let unlisten: (() => void) | null = null;
    let cancelled = false;

    getCurrentWebview()
      .onDragDropEvent((event) => {
        if (cancelled) return;
        const payload = event.payload;
        if (payload.type === "enter") {
          const zone = resolveZone(payload.position, payload.paths);
          setHoveredZoneId(zone?.id ?? null);
        } else if (payload.type === "over") {
          const zone = resolveZone(payload.position);
          setHoveredZoneId(zone?.id ?? null);
        } else if (payload.type === "drop") {
          const zone = resolveZone(payload.position, payload.paths);
          setHoveredZoneId(null);
          if (zone && payload.paths.length > 0) {
            zone.onDrop(payload.paths);
          }
        } else if (payload.type === "leave") {
          setHoveredZoneId(null);
        }
      })
      .then((fn) => {
        if (cancelled) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {
        // Ignore if running outside full webview lifecycle
      });

    return () => {
      cancelled = true;
      if (unlisten) unlisten();
    };
  }, [resolveZone]);

  return (
    <DragDropContext.Provider value={{ hoveredZoneId, registerZone }}>
      {children}
    </DragDropContext.Provider>
  );
}

export function useRegisterDropZone(params: {
  id: string;
  elementRef: RefObject<HTMLElement | null>;
  acceptExtensions?: string[];
  disabled?: boolean;
  onDrop: (paths: string[]) => void;
}): boolean {
  const { hoveredZoneId, registerZone } = useContext(DragDropContext);
  const onDropRef = useRef(params.onDrop);
  onDropRef.current = params.onDrop;

  const extKey = params.acceptExtensions?.join(",") ?? "";

  useEffect(() => {
    return registerZone({
      id: params.id,
      elementRef: params.elementRef,
      acceptExtensions: params.acceptExtensions,
      disabled: params.disabled,
      onDrop: (paths) => onDropRef.current(paths),
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [params.id, params.elementRef, params.disabled, extKey, registerZone]);

  return hoveredZoneId === params.id;
}
