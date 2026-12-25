import { useState } from "react";
import {
  api,
  isTauriRuntime,
  pickSaveFile,
  pickSingleFile,
} from "../api/tauri";
import { CopyPill } from "../components/CopyPill";
import { DropZone } from "../components/DropZone";
import {
  IconArrowRight,
  IconFolderOpen,
  IconLock,
  IconX,
} from "../components/Icons";
import type { EsiConvertResult, EsiDeviceSummary } from "../types/ipc";
import {
  basename,
  dirname,
  formatBytes,
  formatError,
  stem,
} from "../utils/format";

export interface EsiViewProps {
  productionLock: boolean;
  onSendToPackSii: (siiBinPath: string) => void;
}

export function EsiView({ productionLock, onSendToPackSii }: EsiViewProps) {
  const [esiPath, setEsiPath] = useState<string | null>(null);
  const [devices, setDevices] = useState<EsiDeviceSummary[]>([]);
  const [parsing, setParsing] = useState(false);
  const [parseError, setParseError] = useState<string | null>(null);

  const [deviceSelector, setDeviceSelector] = useState<string>("0");
  const [eepromSizeText, setEepromSizeText] = useState<string>("2048");
  const [serialText, setSerialText] = useState<string>("0");
  const [symbol, setSymbol] = useState<string>("g_ecat_sii_image");

  const [binOutPath, setBinOutPath] = useState<string | null>(null);
  const [cHeaderOutPath, setCHeaderOutPath] = useState<string | null>(null);

  const [compareBinPath, setCompareBinPath] = useState<string | null>(null);
  const [ignoreSerial, setIgnoreSerial] = useState<boolean>(false);
  const [semanticCompare, setSemanticCompare] = useState<boolean>(false);

  const [converting, setConverting] = useState(false);
  const [result, setResult] = useState<EsiConvertResult | null>(null);
  const [convertError, setConvertError] = useState<string | null>(null);

  async function loadEsiFile(path: string) {
    setEsiPath(path);
    setResult(null);
    setConvertError(null);
    setParseError(null);

    // Pre-suggest a sibling .bin path if user hasn't picked any output yet
    if (!binOutPath && !cHeaderOutPath) {
      const dir = dirname(path);
      const sep = path.includes("\\") ? "\\" : "/";
      const suggestedBin = dir
        ? `${dir}${sep}${stem(path)}_sii.bin`
        : `${stem(path)}_sii.bin`;
      setBinOutPath(suggestedBin);
    }

    if (!isTauriRuntime()) return;
    setParsing(true);
    try {
      const list = await api.parseEsiDevices(path);
      setDevices(list);
      if (list[0]) {
        setDeviceSelector(String(list[0].index));
      } else {
        setDeviceSelector("0");
      }
    } catch (err) {
      setDevices([]);
      setParseError(formatError(err));
    } finally {
      setParsing(false);
    }
  }

  async function handleBrowseEsi() {
    const picked = await pickSingleFile({
      title: "选择 EtherCAT ESI XML 文件",
      filters: [{ name: "ESI XML", extensions: ["xml"] }],
    });
    if (picked) {
      void loadEsiFile(picked);
    }
  }

  async function handlePickBinOut() {
    const picked = await pickSaveFile({
      title: "选择输出 SII .bin 路径",
      defaultPath: esiPath ? `${stem(esiPath)}_sii.bin` : "sii.bin",
      filters: [{ name: "SII 二进制镜像", extensions: ["bin"] }],
    });
    if (picked) setBinOutPath(picked);
  }

  async function handlePickCHeaderOut() {
    const picked = await pickSaveFile({
      title: "选择输出 C 头文件 (.h) 路径",
      defaultPath: esiPath ? `${stem(esiPath)}_sii_image.h` : "ecat_sii_image.h",
      filters: [{ name: "C 头文件", extensions: ["h"] }],
    });
    if (picked) setCHeaderOutPath(picked);
  }

  async function handlePickCompareBin() {
    const picked = await pickSingleFile({
      title: "选择用于比对的实板 / TwinCAT SII .bin",
      filters: [{ name: "SII 二进制镜像", extensions: ["bin"] }],
    });
    if (picked) setCompareBinPath(picked);
  }

  async function handleConvert() {
    if (!esiPath) return;

    const eepromSizeTrim = eepromSizeText.trim();
    let eepromSize: number | null = null;
    if (eepromSizeTrim) {
      const parsed = Number(eepromSizeTrim);
      if (!Number.isInteger(parsed) || parsed <= 0) {
        setConvertError("EEPROM 容量必须为正整数（字节），或留空自动推导");
        return;
      }
      eepromSize = parsed;
    }

    const serialTrim = serialText.trim();
    const serial = serialTrim
      ? /^0x/i.test(serialTrim)
        ? parseInt(serialTrim, 16)
        : parseInt(serialTrim, 10)
      : 0;
    if (!Number.isFinite(serial) || serial < 0 || serial > 0xffffffff) {
      setConvertError("序列号必须为 0 ~ 0xFFFFFFFF 范围内的无符号 32 位整数");
      return;
    }

    setConverting(true);
    setConvertError(null);
    setResult(null);
    try {
      const res = await api.convertEsiToSii({
        esiPath,
        deviceSelector: deviceSelector.trim() || null,
        eepromSize,
        serial,
        symbol: symbol.trim() || "g_ecat_sii_image",
        binOutPath,
        cHeaderOutPath,
        compareBinPath,
        ignoreSerial,
        semanticCompare,
      });
      setResult(res);
    } catch (err) {
      setConvertError(formatError(err));
    } finally {
      setConverting(false);
    }
  }

  const canConvert =
    !productionLock &&
    Boolean(esiPath) &&
    !parsing &&
    !converting &&
    Boolean(binOutPath || cHeaderOutPath || compareBinPath);

  return (
    <div className="view-stack">
      {productionLock && (
        <div className="lock-ribbon">
          <IconLock size={15} />
          <span>
            <strong>产线只读模式已开启</strong>：ESI 转换功能仅在研发 / 工程模式下可用。
          </span>
        </div>
      )}

      {/* Step 1: Select ESI XML */}
      <section className="card">
        <div className="card__head-inline">
          <div>
            <h2 className="card__title">选择 EtherCAT ESI XML 文件</h2>
            <p className="card__desc">
              自动解析 <code>&lt;Device&gt;</code> 设备条目并生成标准 SII EEPROM 镜像与 C 头文件。
            </p>
          </div>
          {parsing && <span className="badge badge--info">解析设备中...</span>}
        </div>

        <DropZone
          filePath={esiPath}
          disabled={productionLock}
          emptyTitle="拖拽 esi.xml 文件到此处"
          emptyHint="解析设备列表后可导出 SII .bin、C 数组头文件及实板回归比对"
          browseLabel="选择 ESI XML"
          acceptExtensions={["xml"]}
          onDropFiles={(paths) => {
            if (paths[0]) void loadEsiFile(paths[0]);
          }}
          onBrowse={() => void handleBrowseEsi()}
          onClear={() => {
            setEsiPath(null);
            setDevices([]);
            setParseError(null);
            setResult(null);
          }}
        />

        {parseError && (
          <div className="alert alert--error" style={{ marginTop: 12 }}>
            {parseError}
          </div>
        )}

        {devices.length > 0 && (
          <label className="field" style={{ marginTop: 14 }}>
            <span className="field__label">
              目标从站设备（共解析到 {devices.length} 个）
            </span>
            <select
              className="select mono"
              disabled={productionLock}
              value={deviceSelector}
              onChange={(e) => setDeviceSelector(e.target.value)}
            >
              {devices.map((d) => (
                <option key={d.index} value={String(d.index)}>
                  #{d.index} · {d.name}（{d.typeName} · PC={d.productCode} · Rev=
                  {d.revisionNo}）
                </option>
              ))}
            </select>
          </label>
        )}
      </section>

      {/* Step 2: Parameters & Output */}
      <section className="card">
        <h2 className="card__title">生成参数与输出文件</h2>

        <div className="form-grid-3" style={{ marginTop: 12 }}>
          <div className="field">
            <span className="field__label">EEPROM 容量（字节）</span>
            <div className="input-group">
              <input
                type="text"
                disabled={productionLock}
                className="input mono"
                placeholder="自动"
                value={eepromSizeText}
                onChange={(e) => setEepromSizeText(e.target.value)}
              />
              <button
                type="button"
                disabled={productionLock}
                className={`btn btn--xs ${eepromSizeText === "2048" ? "btn--secondary" : "btn--ghost"}`}
                onClick={() => setEepromSizeText("2048")}
              >
                2K
              </button>
              <button
                type="button"
                disabled={productionLock}
                className={`btn btn--xs ${eepromSizeText === "4096" ? "btn--secondary" : "btn--ghost"}`}
                onClick={() => setEepromSizeText("4096")}
              >
                4K
              </button>
              <button
                type="button"
                disabled={productionLock}
                className={`btn btn--xs ${eepromSizeText === "" ? "btn--secondary" : "btn--ghost"}`}
                onClick={() => setEepromSizeText("")}
              >
                自动
              </button>
            </div>
          </div>

          <label className="field">
            <span className="field__label">SerialNo（十进制或 0x 十六进制）</span>
            <input
              type="text"
              disabled={productionLock}
              className="input mono"
              placeholder="0"
              value={serialText}
              onChange={(e) => setSerialText(e.target.value)}
            />
          </label>

          <label className="field">
            <span className="field__label">C 头文件数组符号名</span>
            <input
              type="text"
              disabled={productionLock}
              className="input mono"
              placeholder="g_ecat_sii_image"
              value={symbol}
              onChange={(e) => setSymbol(e.target.value)}
            />
          </label>
        </div>

        <div className="form-grid-2" style={{ marginTop: 12 }}>
          <div className="field">
            <span className="field__label">输出 SII .bin 路径</span>
            <div className="path-picker-row">
              <div className="path-display mono" title={binOutPath ?? ""}>
                {binOutPath ? basename(binOutPath) : "未指定（不输出 .bin）"}
              </div>
              <button
                type="button"
                disabled={productionLock}
                className="btn btn--secondary btn--sm"
                onClick={() => void handlePickBinOut()}
              >
                选择路径
              </button>
              {binOutPath && !productionLock && (
                <button
                  type="button"
                  className="icon-btn icon-btn--danger"
                  title="清除 .bin 输出"
                  onClick={() => setBinOutPath(null)}
                >
                  <IconX size={14} />
                </button>
              )}
            </div>
          </div>

          <div className="field">
            <span className="field__label">输出 C 头文件（.h）路径</span>
            <div className="path-picker-row">
              <div className="path-display mono" title={cHeaderOutPath ?? ""}>
                {cHeaderOutPath ? basename(cHeaderOutPath) : "未指定（不输出 .h）"}
              </div>
              <button
                type="button"
                disabled={productionLock}
                className="btn btn--secondary btn--sm"
                onClick={() => void handlePickCHeaderOut()}
              >
                选择路径
              </button>
              {cHeaderOutPath && !productionLock && (
                <button
                  type="button"
                  className="icon-btn icon-btn--danger"
                  title="清除 .h 输出"
                  onClick={() => setCHeaderOutPath(null)}
                >
                  <IconX size={14} />
                </button>
              )}
            </div>
          </div>
        </div>
      </section>

      {/* Optional Compare BIN */}
      <section className="card">
        <h2 className="card__title">可选：与实板 / TwinCAT 读出的 SII BIN 比对</h2>
        <div className="path-picker-row" style={{ marginTop: 12 }}>
          <div className="path-display mono" title={compareBinPath ?? ""}>
            {compareBinPath
              ? basename(compareBinPath)
              : "未选择基准 SII .bin（仅生成镜像，不比对）"}
          </div>
          <button
            type="button"
            disabled={productionLock}
            className="btn btn--secondary btn--sm"
            onClick={() => void handlePickCompareBin()}
          >
            选择基准 BIN
          </button>
          {compareBinPath && !productionLock && (
            <button
              type="button"
              className="icon-btn icon-btn--danger"
              title="清除比对基准"
              onClick={() => setCompareBinPath(null)}
            >
              <IconX size={14} />
            </button>
          )}
        </div>

        <div className="checkbox-inline-group">
          <label className="checkbox-row">
            <input
              type="checkbox"
              disabled={productionLock || !compareBinPath}
              checked={ignoreSerial}
              onChange={(e) => setIgnoreSerial(e.target.checked)}
            />
            <span>忽略 SerialNo 区域差异（0x001C..0x001F）</span>
          </label>
          <label className="checkbox-row">
            <input
              type="checkbox"
              disabled={productionLock || !compareBinPath}
              checked={semanticCompare}
              onChange={(e) => setSemanticCompare(e.target.checked)}
            />
            <span>启用语义级分类比对</span>
          </label>
        </div>
      </section>

      <div className="cta-bar">
        <button
          type="button"
          className="btn btn--primary btn--lg"
          disabled={!canConvert}
          onClick={() => void handleConvert()}
        >
          {converting ? "正在转换 SII..." : "生成 SII 镜像"}
        </button>
        {!esiPath && (
          <span className="cta-bar__hint">请先拖入或选择 ESI XML 文件</span>
        )}
      </div>

      {convertError && <div className="alert alert--error">{convertError}</div>}

      {/* Result Card */}
      {result && (
        <section className="card result-card">
          <div className="result-card__head">
            <div className="result-card__title-group">
              <span className="status-dot status-dot--ok" />
              <h3 className="result-card__title">SII 镜像已生成</h3>
              <span className="badge badge--neutral">{result.deviceName}</span>
              <span className="badge badge--neutral mono">
                {formatBytes(result.siiSize)}
              </span>
            </div>

            {result.binOutPath && (
              <button
                type="button"
                className="btn btn--primary btn--sm"
                onClick={() =>
                  result.binOutPath && onSendToPackSii(result.binOutPath)
                }
              >
                一键带入首页打 SII 升级包
                <IconArrowRight size={14} />
              </button>
            )}
          </div>

          <div className="copy-pills-grid">
            <CopyPill fullWidth label="SII SHA-256" value={result.binSha256} />
          </div>

          <div className="output-files-list">
            {result.binOutPath && (
              <div className="output-file-row">
                <CopyPill
                  fullWidth
                  compact
                  label="SII BIN"
                  value={result.binOutPath}
                />
                <button
                  type="button"
                  className="btn btn--secondary btn--sm"
                  onClick={() =>
                    result.binOutPath && void api.revealInFolder(result.binOutPath)
                  }
                >
                  <IconFolderOpen size={14} />
                  在文件夹中显示
                </button>
              </div>
            )}
            {result.cHeaderOutPath && (
              <div className="output-file-row">
                <CopyPill
                  fullWidth
                  compact
                  label="C 头文件"
                  value={result.cHeaderOutPath}
                />
                <button
                  type="button"
                  className="btn btn--secondary btn--sm"
                  onClick={() =>
                    result.cHeaderOutPath &&
                    void api.revealInFolder(result.cHeaderOutPath)
                  }
                >
                  <IconFolderOpen size={14} />
                  在文件夹中显示
                </button>
              </div>
            )}
          </div>

          {result.comparePassed !== null && (
            <div
              className={`compare-box ${result.comparePassed ? "compare-box--ok" : "compare-box--fail"}`}
            >
              <div className="compare-box__head">
                <span
                  className={`badge ${result.comparePassed ? "badge--ok" : "badge--danger"}`}
                >
                  {result.comparePassed ? "比对一致" : "存在差异"}
                </span>
                <span>{result.compareSummary}</span>
              </div>
              {result.compareDiffs.length > 0 && (
                <div className="diff-table mono">
                  {result.compareDiffs.map((line, i) => (
                    <div key={i} className="diff-table__row">
                      {line}
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}
        </section>
      )}
    </div>
  );
}
