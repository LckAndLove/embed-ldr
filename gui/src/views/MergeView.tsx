import { useEffect, useMemo, useState } from "react";
import {
  api,
  isTauriRuntime,
  pickMultipleFiles,
  pickSaveFile,
  pickSingleFile,
} from "../api/tauri";
import { CopyPill } from "../components/CopyPill";
import { DropZone } from "../components/DropZone";
import {
  IconAlertTriangle,
  IconFolderOpen,
  IconLock,
  IconPlus,
  IconX,
} from "../components/Icons";
import type {
  AnalyzedRegion,
  MergeAnalysis,
  MergeConfig,
  MergeResult,
} from "../types/ipc";
import {
  basename,
  createClientId,
  dirname,
  extensionLower,
  formatBytes,
  formatBytesCompact,
  formatError,
  formatHex32,
} from "../utils/format";

export interface MergeViewProps {
  productionLock: boolean;
}

const INITIAL_MERGE_CONFIG: MergeConfig = {
  segments: [],
  words: [],
  bigEndian: false,
  flashBase: "0x08000000",
  flashSize: "0x80000",
  fill: 0xff,
  hexOut: null,
  binOut: null,
};

function parseHexOrDec(raw: string): number | null {
  const s = raw.trim();
  if (!s) return null;
  const n = /^0x/i.test(s) ? parseInt(s, 16) : parseInt(s, 10);
  return Number.isFinite(n) && n >= 0 ? n : null;
}

export function MergeView({ productionLock }: MergeViewProps) {
  const [config, setConfig] = useState<MergeConfig>(INITIAL_MERGE_CONFIG);
  const [fillText, setFillText] = useState("0xFF");
  const [overwrite, setOverwrite] = useState(false);

  const [analysis, setAnalysis] = useState<MergeAnalysis | null>(null);
  const [analyzeError, setAnalyzeError] = useState<string | null>(null);
  const [hoveredRegionId, setHoveredRegionId] = useState<string | null>(null);

  const [merging, setMerging] = useState(false);
  const [mergeResult, setMergeResult] = useState<MergeResult | null>(null);
  const [mergeError, setMergeError] = useState<string | null>(null);
  const [ioNotice, setIoNotice] = useState<string | null>(null);
  const [ioError, setIoError] = useState<string | null>(null);

  const hasInputs = config.segments.length > 0 || config.words.length > 0;

  // Live Flash address layout analysis via Rust backend
  useEffect(() => {
    if (!hasInputs || !isTauriRuntime()) {
      setAnalysis(null);
      setAnalyzeError(null);
      return;
    }

    let cancelled = false;
    const timer = window.setTimeout(() => {
      api
        .analyzeMerge({ config, overwrite })
        .then((res) => {
          if (!cancelled) {
            setAnalysis(res);
            setAnalyzeError(null);
          }
        })
        .catch((err) => {
          if (!cancelled) {
            setAnalysis(null);
            setAnalyzeError(formatError(err));
          }
        });
    }, 150);

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [config, overwrite, hasInputs]);

  function appendSegmentPaths(paths: string[]) {
    if (productionLock) return;
    const additions = paths.map((p) => {
      const ext = extensionLower(p);
      return {
        id: createClientId("seg"),
        path: p,
        addr: ext === "bin" ? (config.flashBase || "0x08000000") : null,
      };
    });
    setConfig((prev) => {
      let nextHexOut = prev.hexOut;
      if (!nextHexOut && !prev.binOut && paths[0]) {
        const dir = dirname(paths[0]);
        const sep = paths[0].includes("\\") ? "\\" : "/";
        nextHexOut = dir ? `${dir}${sep}merged.hex` : "merged.hex";
      }
      return {
        ...prev,
        segments: [...prev.segments, ...additions],
        hexOut: nextHexOut,
      };
    });
    setMergeResult(null);
  }

  async function handleBrowseAddSegments() {
    const picked = await pickMultipleFiles({
      title: "添加镜像文件 (.bin / .hex)",
      filters: [{ name: "固件镜像", extensions: ["bin", "hex", "ihex"] }],
    });
    if (picked.length > 0) {
      appendSegmentPaths(picked);
    }
  }

  async function handleReplaceSegmentPath(id: string) {
    const picked = await pickSingleFile({
      title: "选择段镜像文件",
      filters: [{ name: "固件镜像", extensions: ["bin", "hex", "ihex"] }],
    });
    if (!picked) return;
    setConfig((prev) => ({
      ...prev,
      segments: prev.segments.map((s) =>
        s.id === id ? { ...s, path: picked } : s,
      ),
    }));
  }

  function handleAddWord() {
    setConfig((prev) => ({
      ...prev,
      words: [
        ...prev.words,
        {
          id: createClientId("word"),
          addr: "0x0801FFFC",
          value: "0xA5A55A5A",
        },
      ],
    }));
    setMergeResult(null);
  }

  async function handleImportMergeJson() {
    setIoError(null);
    const picked = await pickSingleFile({
      title: "导入 ecat-merge.json",
      filters: [{ name: "JSON 配置文件", extensions: ["json"] }],
    });
    if (!picked) return;
    try {
      const loaded = await api.importMergeJson(picked);
      setConfig(loaded);
      setFillText(`0x${(loaded.fill & 0xff).toString(16).toUpperCase().padStart(2, "0")}`);
      setIoNotice(`已导入 ${basename(picked)}`);
      setMergeResult(null);
    } catch (err) {
      setIoError(formatError(err));
    }
  }

  async function handleExportMergeJson() {
    setIoError(null);
    const picked = await pickSaveFile({
      title: "导出 ecat-merge.json",
      defaultPath: "ecat-merge.json",
      filters: [{ name: "JSON 配置文件", extensions: ["json"] }],
    });
    if (!picked) return;
    try {
      const saved = await api.exportMergeJson(picked, config, true);
      setIoNotice(`已导出 ${basename(saved)}`);
    } catch (err) {
      setIoError(formatError(err));
    }
  }

  async function handlePickHexOut() {
    const picked = await pickSaveFile({
      title: "选择合并输出 Intel HEX 路径",
      defaultPath: "factory-image.hex",
      filters: [{ name: "Intel HEX", extensions: ["hex"] }],
    });
    if (picked) {
      setConfig((prev) => ({ ...prev, hexOut: picked }));
    }
  }

  async function handlePickBinOut() {
    const picked = await pickSaveFile({
      title: "选择合并输出平铺 BIN 路径",
      defaultPath: "factory-image.bin",
      filters: [{ name: "二进制镜像", extensions: ["bin"] }],
    });
    if (picked) {
      setConfig((prev) => ({ ...prev, binOut: picked }));
    }
  }

  async function handleExecuteMerge() {
    if (!canMerge) return;
    setMerging(true);
    setMergeError(null);
    setMergeResult(null);
    try {
      const res = await api.executeMerge({ config, overwrite });
      setMergeResult(res);
    } catch (err) {
      setMergeError(formatError(err));
    } finally {
      setMerging(false);
    }
  }

  // Compute Flash map layout coordinates & conflict sets
  const flashMap = useMemo(() => {
    if (!analysis || analysis.regions.length === 0) return null;

    const flashBase = analysis.flashBase;
    const flashSize = analysis.flashSize;
    const flashEnd =
      flashBase !== null && flashSize !== null && flashSize > 0
        ? flashBase + flashSize
        : null;

    const minData = analysis.minAddr ?? analysis.regions[0]?.startAddr ?? 0;
    const maxData = analysis.maxEnd ?? analysis.regions[0]?.endAddr ?? 1;

    const viewStart =
      flashBase !== null ? Math.min(flashBase, minData) : minData;
    const viewEnd = flashEnd !== null ? Math.max(flashEnd, maxData) : maxData;
    const span = Math.max(1, viewEnd - viewStart);

    const overlappingLabels = new Set<string>();
    for (const ov of analysis.overlaps) {
      overlappingLabels.add(ov.regionA);
      overlappingLabels.add(ov.regionB);
    }

    const regions = analysis.regions.map((r) => {
      const isOut =
        flashBase !== null &&
        flashEnd !== null &&
        (r.startAddr < flashBase || r.endAddr > flashEnd);
      const isOverlap =
        overlappingLabels.has(r.label) || overlappingLabels.has(r.id);
      const leftPct = ((r.startAddr - viewStart) / span) * 100;
      const rawWidthPct = ((r.endAddr - r.startAddr) / span) * 100;
      const widthPct = Math.max(0.9, Math.min(100 - leftPct, rawWidthPct));

      return {
        region: r,
        leftPct,
        widthPct,
        isOut,
        isOverlap,
      };
    });

    const flashWindow =
      flashBase !== null && flashEnd !== null
        ? {
            leftPct: ((flashBase - viewStart) / span) * 100,
            widthPct: ((flashEnd - flashBase) / span) * 100,
            flashBase,
            flashEnd,
          }
        : null;

    const overlapBands = analysis.overlaps
      .map((ov) => {
        const s = parseHexOrDec(ov.overlapStartHex);
        const e = parseHexOrDec(ov.overlapEndHex);
        if (s === null || e === null || e <= s) return null;
        const leftPct = ((s - viewStart) / span) * 100;
        const widthPct = Math.max(0.8, ((e - s) / span) * 100);
        return { ov, leftPct, widthPct };
      })
      .filter((x): x is NonNullable<typeof x> => x !== null);

    return {
      viewStart,
      viewEnd,
      span,
      flashWindow,
      regions,
      overlapBands,
    };
  }, [analysis]);

  const hoveredRegion: AnalyzedRegion | null = useMemo(() => {
    if (!hoveredRegionId || !analysis) return null;
    return analysis.regions.find((r) => r.id === hoveredRegionId) ?? null;
  }, [hoveredRegionId, analysis]);

  const hasOutputTarget = Boolean(config.hexOut || config.binOut);
  const canMerge =
    !productionLock &&
    hasInputs &&
    hasOutputTarget &&
    Boolean(analysis?.valid) &&
    !merging;

  return (
    <div className="view-stack">
      {productionLock && (
        <div className="lock-ribbon">
          <IconLock size={15} />
          <span>
            <strong>产线只读模式已开启</strong>：合包编辑已锁定，退出只读模式后可修改段列表并执行合包。
          </span>
        </div>
      )}

      {/* Toolbar */}
      <section className="toolbar-bar">
        <div className="toolbar-bar__left">
          <button
            type="button"
            className="btn btn--secondary btn--sm"
            disabled={productionLock}
            onClick={() => void handleImportMergeJson()}
          >
            导入 ecat-merge.json
          </button>
          <button
            type="button"
            className="btn btn--secondary btn--sm"
            onClick={() => void handleExportMergeJson()}
          >
            导出 ecat-merge.json
          </button>
          {ioNotice && <span className="inline-note">{ioNotice}</span>}
        </div>
        {!productionLock && hasInputs && (
          <button
            type="button"
            className="btn btn--ghost btn--sm btn--danger-text"
            onClick={() => {
              setConfig((prev) => ({ ...prev, segments: [], words: [] }));
              setMergeResult(null);
            }}
          >
            清空区段
          </button>
        )}
      </section>

      {ioError && <div className="alert alert--error">{ioError}</div>}

      {/* Visual Flash Address Map */}
      <section className="card">
        <div className="card__head-inline">
          <div>
            <h2 className="card__title">Flash 地址空间分布图</h2>
            <p className="card__desc">
              实时检测 Bootloader、App 与状态字的地址重叠与容量越界。
            </p>
          </div>
          {analysis && (
            <span
              className={`badge ${analysis.valid ? "badge--ok" : "badge--danger"}`}
            >
              {analysis.valid
                ? `布局合法 · 共 ${analysis.regions.length} 个区段`
                : "存在地址冲突或错误"}
            </span>
          )}
        </div>

        {flashMap ? (
          <div className="flash-map">
            <div className="flash-map__track">
              {flashMap.flashWindow && (
                <div
                  className="flash-map__bounds"
                  style={{
                    left: `${flashMap.flashWindow.leftPct}%`,
                    width: `${flashMap.flashWindow.widthPct}%`,
                  }}
                  title={`Flash 有效边界：${formatHex32(flashMap.flashWindow.flashBase)} .. ${formatHex32(flashMap.flashWindow.flashEnd)}`}
                />
              )}

              {flashMap.regions.map(
                ({ region, leftPct, widthPct, isOut, isOverlap }) => (
                  <div
                    key={region.id}
                    className={[
                      "flash-map__seg",
                      `flash-map__seg--${region.kind}`,
                      isOverlap || isOut ? "flash-map__seg--conflict" : "",
                      hoveredRegionId === region.id ? "is-hovered" : "",
                    ]
                      .filter(Boolean)
                      .join(" ")}
                    style={{
                      left: `${leftPct}%`,
                      width: `${widthPct}%`,
                    }}
                    onMouseEnter={() => setHoveredRegionId(region.id)}
                    onMouseLeave={() => setHoveredRegionId(null)}
                    title={`${region.label}: ${formatHex32(region.startAddr)} .. ${formatHex32(region.endAddr)} (${formatBytes(region.size)})`}
                  />
                ),
              )}

              {flashMap.overlapBands.map(({ ov, leftPct, widthPct }, i) => (
                <div
                  key={`ov-${i}`}
                  className="flash-map__overlap-band"
                  style={{
                    left: `${leftPct}%`,
                    width: `${widthPct}%`,
                  }}
                  title={ov.message}
                />
              ))}
            </div>

            <div className="flash-map__ruler mono">
              <span>{formatHex32(flashMap.viewStart)}</span>
              <span>
                {hoveredRegion
                  ? `${hoveredRegion.label}：${formatHex32(hoveredRegion.startAddr)} ~ ${formatHex32(hoveredRegion.endAddr)} (${formatBytes(hoveredRegion.size)})`
                  : `跨度 ${formatBytesCompact(flashMap.span)}`}
              </span>
              <span>{formatHex32(flashMap.viewEnd)}</span>
            </div>

            <div className="flash-map__legend">
              {flashMap.regions.map(({ region, isOut, isOverlap }) => (
                <div
                  key={region.id}
                  className={`flash-legend-chip ${isOut || isOverlap ? "is-conflict" : ""}`}
                  onMouseEnter={() => setHoveredRegionId(region.id)}
                  onMouseLeave={() => setHoveredRegionId(null)}
                >
                  <span
                    className={`legend-dot legend-dot--${
                      isOut || isOverlap ? "conflict" : region.kind
                    }`}
                  />
                  <span className="flash-legend-chip__name">{region.label}</span>
                  <span className="flash-legend-chip__addr mono">
                    {formatHex32(region.startAddr)}–{formatHex32(region.endAddr)}
                  </span>
                  <span className="text-muted mono">
                    ({formatBytesCompact(region.size)})
                  </span>
                </div>
              ))}
            </div>
          </div>
        ) : (
          <div className="flash-map-empty">
            添加下方镜像文件或 32 位写入字后，将在此实时绘制 Flash 地址分布图。
          </div>
        )}

        {analyzeError && <div className="alert alert--error">{analyzeError}</div>}

        {analysis && analysis.overlaps.length > 0 && (
          <div className="alert alert--error">
            <div className="alert__content">
              <div className="alert__title">
                <IconAlertTriangle size={15} />
                <span>检测到地址重叠（禁止合包）</span>
              </div>
              <ul className="compact-list mono">
                {analysis.overlaps.map((ov, i) => (
                  <li key={i}>
                    {ov.regionA} 与 {ov.regionB} 在 {ov.overlapStartHex}..
                    {ov.overlapEndHex} 重叠 — {ov.message}
                  </li>
                ))}
              </ul>
            </div>
          </div>
        )}

        {analysis && analysis.outOfBounds.length > 0 && (
          <div className="alert alert--error">
            <div className="alert__content">
              <div className="alert__title">
                <IconAlertTriangle size={15} />
                <span>超出 Flash 容量边界</span>
              </div>
              <ul className="compact-list">
                {analysis.outOfBounds.map((msg, i) => (
                  <li key={i}>{msg}</li>
                ))}
              </ul>
            </div>
          </div>
        )}

        {analysis && analysis.errors.length > 0 && (
          <div className="alert alert--error">
            <ul className="compact-list">
              {analysis.errors.map((msg, i) => (
                <li key={i}>{msg}</li>
              ))}
            </ul>
          </div>
        )}
      </section>

      {/* Segments List (Two-way management) */}
      <section className="card">
        <div className="card__head-inline">
          <div>
            <h2 className="card__title">镜像段列表（.bin / .hex）</h2>
            <p className="card__desc">
              <code>.bin</code> 需指定起始地址；<code>.hex</code> 可留空使用文件内建地址。
            </p>
          </div>
          {!productionLock && (
            <button
              type="button"
              className="btn btn--secondary btn--sm"
              onClick={() => void handleBrowseAddSegments()}
            >
              <IconPlus size={14} />
              添加镜像文件
            </button>
          )}
        </div>

        <DropZone
          compact
          disabled={productionLock}
          emptyTitle="拖拽一个或多个 .bin / .hex 文件到此处追加"
          emptyHint="支持 Bootloader + App 多段合并"
          browseLabel="选择文件"
          acceptExtensions={["bin", "hex", "ihex"]}
          onDropFiles={appendSegmentPaths}
          onBrowse={() => void handleBrowseAddSegments()}
        />

        {config.segments.length > 0 && (
          <div className="editable-table">
            {config.segments.map((seg) => {
              const ext = extensionLower(seg.path);
              const isBin = ext === "bin";
              return (
                <div key={seg.id} className="editable-row">
                  <span
                    className={`badge ${isBin ? "badge--indigo" : "badge--teal"} mono`}
                  >
                    {ext ? ext.toUpperCase() : "FILE"}
                  </span>
                  <div className="editable-row__path" title={seg.path}>
                    <div className="editable-row__filename mono">
                      {basename(seg.path)}
                    </div>
                    <div className="editable-row__sub mono">{seg.path}</div>
                  </div>
                  <input
                    type="text"
                    className="input input--sm mono editable-row__addr"
                    disabled={productionLock}
                    placeholder={isBin ? "必填如 0x08000000" : "可选基址偏移"}
                    value={seg.addr ?? ""}
                    onChange={(e) => {
                      const val = e.target.value;
                      setConfig((prev) => ({
                        ...prev,
                        segments: prev.segments.map((item) =>
                          item.id === seg.id
                            ? { ...item, addr: val.trim() ? val : null }
                            : item,
                        ),
                      }));
                    }}
                  />
                  {!productionLock && (
                    <div className="editable-row__ops">
                      <button
                        type="button"
                        className="btn btn--ghost btn--xs"
                        onClick={() => void handleReplaceSegmentPath(seg.id)}
                      >
                        换文件
                      </button>
                      <button
                        type="button"
                        className="row-delete-btn row-delete-btn--visible-hover"
                        title="删除此镜像段"
                        aria-label="删除镜像段"
                        onClick={() =>
                          setConfig((prev) => ({
                            ...prev,
                            segments: prev.segments.filter((x) => x.id !== seg.id),
                          }))
                        }
                      >
                        <IconX size={14} />
                      </button>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </section>

      {/* 32-bit Magic Words List (Two-way management) */}
      <section className="card">
        <div className="card__head-inline">
          <div>
            <h2 className="card__title">32 位写入字（Magic / 元数据字）</h2>
            <p className="card__desc">
              用于写入出厂有效标志、Bootloader 状态字等 4 字节常量。
            </p>
          </div>
          <div className="inline-actions">
            <div className="segmented segmented--sm">
              <button
                type="button"
                disabled={productionLock}
                className={`segmented__btn ${!config.bigEndian ? "is-active" : ""}`}
                onClick={() =>
                  setConfig((prev) => ({ ...prev, bigEndian: false }))
                }
              >
                小端 LE
              </button>
              <button
                type="button"
                disabled={productionLock}
                className={`segmented__btn ${config.bigEndian ? "is-active" : ""}`}
                onClick={() =>
                  setConfig((prev) => ({ ...prev, bigEndian: true }))
                }
              >
                大端 BE
              </button>
            </div>
            {!productionLock && (
              <button
                type="button"
                className="btn btn--secondary btn--sm"
                onClick={handleAddWord}
              >
                <IconPlus size={14} />
                添加写入字
              </button>
            )}
          </div>
        </div>

        {config.words.length === 0 ? (
          <div className="empty-hint-small">
            暂无 32 位写入字（如需写入有效标志字，可点击右上角「添加写入字」）。
          </div>
        ) : (
          <div className="editable-table">
            {config.words.map((w) => (
              <div key={w.id} className="editable-row editable-row--word">
                <span className="badge badge--violet mono">WORD</span>
                <label className="inline-field">
                  <span className="inline-field__label">地址</span>
                  <input
                    type="text"
                    disabled={productionLock}
                    className="input input--sm mono"
                    placeholder="0x0801FFFC"
                    value={w.addr}
                    onChange={(e) =>
                      setConfig((prev) => ({
                        ...prev,
                        words: prev.words.map((item) =>
                          item.id === w.id ? { ...item, addr: e.target.value } : item,
                        ),
                      }))
                    }
                  />
                </label>
                <label className="inline-field">
                  <span className="inline-field__label">32 位值</span>
                  <input
                    type="text"
                    disabled={productionLock}
                    className="input input--sm mono"
                    placeholder="0xA5A55A5A"
                    value={w.value}
                    onChange={(e) =>
                      setConfig((prev) => ({
                        ...prev,
                        words: prev.words.map((item) =>
                          item.id === w.id ? { ...item, value: e.target.value } : item,
                        ),
                      }))
                    }
                  />
                </label>
                {!productionLock && (
                  <button
                    type="button"
                    className="row-delete-btn row-delete-btn--visible-hover"
                    title="删除此写入字"
                    aria-label="删除写入字"
                    onClick={() =>
                      setConfig((prev) => ({
                        ...prev,
                        words: prev.words.filter((x) => x.id !== w.id),
                      }))
                    }
                  >
                    <IconX size={14} />
                  </button>
                )}
              </div>
            ))}
          </div>
        )}
      </section>

      {/* Flash Bounds & Outputs */}
      <section className="card">
        <h2 className="card__title">Flash 边界与输出镜像</h2>
        <div className="form-grid-3" style={{ marginTop: 12 }}>
          <label className="field">
            <span className="field__label">Flash 基地址（可选）</span>
            <input
              type="text"
              disabled={productionLock}
              className="input mono"
              placeholder="0x08000000"
              value={config.flashBase ?? ""}
              onChange={(e) =>
                setConfig((prev) => ({
                  ...prev,
                  flashBase: e.target.value.trim() ? e.target.value : null,
                }))
              }
            />
          </label>
          <label className="field">
            <span className="field__label">Flash 总容量（可选）</span>
            <input
              type="text"
              disabled={productionLock}
              className="input mono"
              placeholder="0x80000 或 524288"
              value={config.flashSize ?? ""}
              onChange={(e) =>
                setConfig((prev) => ({
                  ...prev,
                  flashSize: e.target.value.trim() ? e.target.value : null,
                }))
              }
            />
          </label>
          <label className="field">
            <span className="field__label">空洞填充字节（BIN 平铺）</span>
            <input
              type="text"
              disabled={productionLock}
              className="input mono"
              placeholder="0xFF"
              value={fillText}
              onChange={(e) => {
                const raw = e.target.value;
                setFillText(raw);
                const parsed = parseHexOrDec(raw);
                if (parsed !== null && parsed <= 255) {
                  setConfig((prev) => ({ ...prev, fill: parsed }));
                }
              }}
            />
          </label>
        </div>

        <div className="form-grid-2" style={{ marginTop: 12 }}>
          <div className="field">
            <span className="field__label">输出 Intel HEX 路径</span>
            <div className="path-picker-row">
              <div className="path-display mono" title={config.hexOut ?? ""}>
                {config.hexOut ? basename(config.hexOut) : "未指定（不输出 .hex）"}
              </div>
              <button
                type="button"
                disabled={productionLock}
                className="btn btn--secondary btn--sm"
                onClick={() => void handlePickHexOut()}
              >
                选择路径
              </button>
              {config.hexOut && !productionLock && (
                <button
                  type="button"
                  className="icon-btn icon-btn--danger"
                  title="清除 .hex 输出"
                  onClick={() => setConfig((prev) => ({ ...prev, hexOut: null }))}
                >
                  <IconX size={14} />
                </button>
              )}
            </div>
          </div>

          <div className="field">
            <span className="field__label">输出平铺 BIN 路径</span>
            <div className="path-picker-row">
              <div className="path-display mono" title={config.binOut ?? ""}>
                {config.binOut ? basename(config.binOut) : "未指定（不输出 .bin）"}
              </div>
              <button
                type="button"
                disabled={productionLock}
                className="btn btn--secondary btn--sm"
                onClick={() => void handlePickBinOut()}
              >
                选择路径
              </button>
              {config.binOut && !productionLock && (
                <button
                  type="button"
                  className="icon-btn icon-btn--danger"
                  title="清除 .bin 输出"
                  onClick={() => setConfig((prev) => ({ ...prev, binOut: null }))}
                >
                  <IconX size={14} />
                </button>
              )}
            </div>
          </div>
        </div>

        <label className="checkbox-row" style={{ marginTop: 12 }}>
          <input
            type="checkbox"
            disabled={productionLock}
            checked={overwrite}
            onChange={(e) => setOverwrite(e.target.checked)}
          />
          <span>允许覆盖已有输出文件</span>
        </label>
      </section>

      <div className="cta-bar">
        <button
          type="button"
          className="btn btn--primary btn--lg"
          disabled={!canMerge}
          onClick={() => void handleExecuteMerge()}
        >
          {merging ? "正在合并镜像..." : "一键合并出厂镜像"}
        </button>
        {!hasOutputTarget && (
          <span className="cta-bar__hint">请至少指定一个 .hex 或 .bin 输出路径</span>
        )}
      </div>

      {mergeError && <div className="alert alert--error">{mergeError}</div>}

      {mergeResult && (
        <section className="card result-card">
          <div className="result-card__head">
            <div className="result-card__title-group">
              <span className="status-dot status-dot--ok" />
              <h3 className="result-card__title">出厂镜像合并完成</h3>
              <span className="badge badge--neutral mono">
                {mergeResult.segmentCount} 段 · {mergeResult.minAddrHex} ~{" "}
                {mergeResult.maxEndHex}
              </span>
            </div>
          </div>

          <div className="output-files-list">
            {mergeResult.hexOutPath && (
              <div className="output-file-row">
                <CopyPill
                  fullWidth
                  compact
                  label={`HEX (${formatBytesCompact(mergeResult.hexSize)})`}
                  value={mergeResult.hexOutPath}
                />
                <button
                  type="button"
                  className="btn btn--secondary btn--sm"
                  onClick={() =>
                    mergeResult.hexOutPath &&
                    void api.revealInFolder(mergeResult.hexOutPath)
                  }
                >
                  <IconFolderOpen size={14} />
                  在文件夹中显示
                </button>
              </div>
            )}
            {mergeResult.binOutPath && (
              <div className="output-file-row">
                <CopyPill
                  fullWidth
                  compact
                  label={`BIN (${formatBytesCompact(mergeResult.binSize)})`}
                  value={mergeResult.binOutPath}
                />
                <button
                  type="button"
                  className="btn btn--secondary btn--sm"
                  onClick={() =>
                    mergeResult.binOutPath &&
                    void api.revealInFolder(mergeResult.binOutPath)
                  }
                >
                  <IconFolderOpen size={14} />
                  在文件夹中显示
                </button>
              </div>
            )}
          </div>
        </section>
      )}
    </div>
  );
}
