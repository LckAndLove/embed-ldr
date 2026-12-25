import { useEffect, useRef, useState } from "react";
import { copyToClipboard } from "../utils/format";
import { IconCheck, IconCopy } from "./Icons";

export interface CopyPillProps {
  value: string;
  label?: string;
  displayValue?: string;
  meta?: string;
  hero?: boolean;
  compact?: boolean;
  fullWidth?: boolean;
  title?: string;
  className?: string;
}

/**
 * Quiet elastic copy pill:
 * Strictly uses subtle press-and-rebound scale animation + minimalist icon tick.
 * Never renders toast banners or English popups.
 */
export function CopyPill({
  value,
  label,
  displayValue,
  meta,
  hero = false,
  compact = false,
  fullWidth = false,
  title,
  className = "",
}: CopyPillProps) {
  const [popping, setPopping] = useState(false);
  const [tickActive, setTickActive] = useState(false);
  const popTimerRef = useRef<number | null>(null);
  const tickTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (popTimerRef.current !== null) window.clearTimeout(popTimerRef.current);
      if (tickTimerRef.current !== null) window.clearTimeout(tickTimerRef.current);
    };
  }, []);

  const handleCopy = async () => {
    if (!value) return;
    await copyToClipboard(value);

    // Retrigger elastic CSS keyframe cleanly even on rapid repeat clicks
    setPopping(false);
    window.requestAnimationFrame(() => {
      setPopping(true);
    });
    setTickActive(true);

    if (popTimerRef.current !== null) window.clearTimeout(popTimerRef.current);
    if (tickTimerRef.current !== null) window.clearTimeout(tickTimerRef.current);

    popTimerRef.current = window.setTimeout(() => {
      setPopping(false);
    }, 380);
    tickTimerRef.current = window.setTimeout(() => {
      setTickActive(false);
    }, 900);
  };

  const classes = [
    "copy-pill",
    hero ? "copy-pill--hero" : "",
    compact ? "copy-pill--compact" : "",
    fullWidth ? "copy-pill--full" : "",
    popping ? "is-elastic-pop" : "",
    tickActive ? "is-tick-active" : "",
    className,
  ]
    .filter(Boolean)
    .join(" ");

  return (
    <button
      type="button"
      className={classes}
      onClick={handleCopy}
      title={title ?? `点击复制：${value}`}
      aria-label={`点击复制${label ? ` ${label}` : ""}`}
    >
      {label && <span className="copy-pill__label">{label}</span>}
      <span className="copy-pill__value mono">{displayValue ?? value}</span>
      {meta && <span className="copy-pill__meta">{meta}</span>}
      <span className="copy-pill__icon" aria-hidden="true">
        {tickActive ? (
          <IconCheck size={hero ? 16 : 13} />
        ) : (
          <IconCopy size={hero ? 16 : 13} />
        )}
      </span>
    </button>
  );
}
