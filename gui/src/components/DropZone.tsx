import { useId, useRef, type ReactNode } from "react";
import { useRegisterDropZone } from "../context/DragDropContext";
import { basename } from "../utils/format";
import { IconFile, IconUpload, IconX } from "./Icons";

export interface DropZoneProps {
  filePath?: string | null;
  fileSizeText?: string | null;
  emptyTitle: string;
  emptyHint: string;
  browseLabel?: string;
  acceptExtensions?: string[];
  disabled?: boolean;
  compact?: boolean;
  onDropFiles: (paths: string[]) => void;
  onBrowse: () => void;
  onClear?: () => void;
  footer?: ReactNode;
}

export function DropZone({
  filePath,
  fileSizeText,
  emptyTitle,
  emptyHint,
  browseLabel = "选择文件",
  acceptExtensions,
  disabled = false,
  compact = false,
  onDropFiles,
  onBrowse,
  onClear,
  footer,
}: DropZoneProps) {
  const zoneId = useId();
  const boxRef = useRef<HTMLDivElement | null>(null);

  const isHovering = useRegisterDropZone({
    id: zoneId,
    elementRef: boxRef,
    acceptExtensions,
    disabled,
    onDrop: onDropFiles,
  });

  const hasFile = Boolean(filePath);

  return (
    <div
      ref={boxRef}
      className={[
        "dropzone",
        hasFile ? "dropzone--filled" : "",
        isHovering ? "dropzone--dragging" : "",
        compact ? "dropzone--compact" : "",
        disabled ? "dropzone--disabled" : "",
      ]
        .filter(Boolean)
        .join(" ")}
      onDragOver={(e) => e.preventDefault()}
      onDrop={(e) => e.preventDefault()}
    >
      {hasFile && filePath ? (
        <div className="dropzone__filled-row">
          <div className="dropzone__file-icon">
            <IconFile size={20} />
          </div>
          <div className="dropzone__file-meta">
            <div className="dropzone__file-title-row">
              <span className="dropzone__filename mono">{basename(filePath)}</span>
              {fileSizeText && (
                <span className="badge badge--neutral mono">{fileSizeText}</span>
              )}
            </div>
            <div className="dropzone__filepath mono" title={filePath}>
              {filePath}
            </div>
          </div>
          <div className="dropzone__actions">
            {!disabled && (
              <button
                type="button"
                className="btn btn--secondary btn--sm"
                onClick={onBrowse}
              >
                更换文件
              </button>
            )}
            {!disabled && onClear && (
              <button
                type="button"
                className="icon-btn icon-btn--danger"
                onClick={onClear}
                title="移除当前文件"
                aria-label="移除当前文件"
              >
                <IconX size={14} />
              </button>
            )}
          </div>
        </div>
      ) : (
        <div className="dropzone__empty">
          <div className="dropzone__upload-icon">
            <IconUpload size={compact ? 18 : 22} />
          </div>
          <div className="dropzone__empty-text">
            <div className="dropzone__empty-title">
              {isHovering ? "松开鼠标以载入文件" : emptyTitle}
            </div>
            <div className="dropzone__empty-hint">{emptyHint}</div>
          </div>
          {!disabled && (
            <button
              type="button"
              className="btn btn--secondary btn--sm"
              onClick={onBrowse}
            >
              {browseLabel}
            </button>
          )}
        </div>
      )}
      {footer && <div className="dropzone__footer">{footer}</div>}
    </div>
  );
}
