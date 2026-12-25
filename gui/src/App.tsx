import { useCallback, useEffect, useState, type ReactNode } from "react";
import { api, isTauriRuntime } from "./api/tauri";
import {
  IconCpu,
  IconLayers,
  IconLock,
  IconPackage,
  IconShieldCheck,
  IconUnlock,
} from "./components/Icons";
import { ProfileModal } from "./components/ProfileModal";
import { DragDropProvider } from "./context/DragDropContext";
import type { AppInfo, ProfileConfig, SavedProfile } from "./types/ipc";
import { createClientId } from "./utils/format";
import { EsiView } from "./views/EsiView";
import { InspectView } from "./views/InspectView";
import { MergeView } from "./views/MergeView";
import { PackView } from "./views/PackView";

type TabId = "pack" | "inspect" | "merge" | "esi";

interface NavItem {
  id: TabId;
  label: string;
  subtitle: string;
  badge?: string;
  icon: ReactNode;
}

const NAV_ITEMS: NavItem[] = [
  {
    id: "pack",
    label: "生成升级包",
    subtitle: "将纯 App 固件封装为标准 .efw 容器，自动校核 31B FoE 文件名与可选签名",
    icon: <IconPackage size={17} />,
  },
  {
    id: "inspect",
    label: "查验 / 解包",
    subtitle: "核验 .efw 双 CRC32、Ed25519ph 公钥签名、模板一致性及提取 .bin 载荷",
    icon: <IconShieldCheck size={17} />,
  },
  {
    id: "merge",
    label: "产线合包",
    subtitle: "合并 Bootloader、App 与 32 位写入字，实时可视化检查 Flash 地址重叠",
    icon: <IconLayers size={17} />,
  },
  {
    id: "esi",
    label: "ESI 转 SII",
    subtitle: "从标准 EtherCAT ESI XML 生成 SII EEPROM 镜像与 C 头文件",
    badge: "进阶",
    icon: <IconCpu size={17} />,
  },
];

export function App() {
  const [activeTab, setActiveTab] = useState<TabId>("pack");
  const [profiles, setProfiles] = useState<SavedProfile[]>([]);
  const [activeProfileId, setActiveProfileId] = useState<string | null>(null);
  const [appInfo, setAppInfo] = useState<AppInfo | null>(null);
  const [productionLock, setProductionLock] = useState(false);

  const [profileModalOpen, setProfileModalOpen] = useState(false);
  const [profileModalEditId, setProfileModalEditId] = useState<string | null>(
    null,
  );

  const [prefillSii, setPrefillSii] = useState<{
    binPath: string;
    nonce: number;
  } | null>(null);
  const [externalEfw, setExternalEfw] = useState<{
    path: string;
    nonce: number;
  } | null>(null);

  const loadProfiles = useCallback(async () => {
    if (!isTauriRuntime()) return;
    try {
      const list = await api.listProfiles();
      setProfiles(list);
      setActiveProfileId((prev) => {
        if (prev && list.some((p) => p.id === prev)) return prev;
        return list[0]?.id ?? null;
      });
    } catch {
      // Non-fatal on initial startup
    }
  }, []);

  useEffect(() => {
    void loadProfiles();
    if (!isTauriRuntime()) return;
    api
      .getAppInfo()
      .then((info) => setAppInfo(info))
      .catch(() => {});
  }, [loadProfiles]);

  const handleToggleProductionLock = () => {
    setProductionLock((prev) => {
      const next = !prev;
      if (next) {
        setProfileModalOpen(false);
        setActiveTab("inspect");
      }
      return next;
    });
  };

  const handleProfileSaved = (saved: SavedProfile) => {
    setProfiles((prev) => {
      const idx = prev.findIndex((p) => p.id === saved.id);
      if (idx >= 0) {
        const next = [...prev];
        next[idx] = saved;
        return next;
      }
      return [...prev, saved];
    });
    setActiveProfileId(saved.id);
  };

  const handleProfileDeleted = async (id: string) => {
    if (isTauriRuntime()) {
      await api.deleteProfile(id);
    }
    setProfiles((prev) => {
      const remaining = prev.filter((p) => p.id !== id);
      setActiveProfileId((cur) =>
        cur === id ? (remaining[0]?.id ?? null) : cur,
      );
      return remaining;
    });
  };

  const handleProfileDeletedFromModal = (id: string) => {
    setProfiles((prev) => {
      const remaining = prev.filter((p) => p.id !== id);
      setActiveProfileId((cur) =>
        cur === id ? (remaining[0]?.id ?? null) : cur,
      );
      return remaining;
    });
  };

  const handleSaveConfigAsProfile = async (
    config: ProfileConfig,
    suggestedLabel: string,
  ) => {
    const newProfile: SavedProfile = {
      id: createClientId("profile"),
      label: suggestedLabel,
      stackHint: config.foePacketSize > 0 ? "soes" : "ssc",
      maxSizeBytes: null,
      trustedPublicKeyPath: null,
      config: { ...config },
    };
    const saved = isTauriRuntime()
      ? await api.saveProfile(newProfile)
      : newProfile;
    handleProfileSaved(saved);
  };

  const handleSendToPackSii = (siiBinPath: string) => {
    setPrefillSii({ binPath: siiBinPath, nonce: Date.now() });
    setActiveTab("pack");
  };

  const handleInspectEfw = (efwPath: string) => {
    setExternalEfw({ path: efwPath, nonce: Date.now() });
    setActiveTab("inspect");
  };

  const currentNav =
    NAV_ITEMS.find((n) => n.id === activeTab) ?? NAV_ITEMS[0]!;

  return (
    <DragDropProvider>
      <div
        className={`app-shell ${productionLock ? "app-shell--locked" : ""}`}
      >
        {/* Left Navigation Sidebar */}
        <aside className="sidebar">
          <div className="sidebar__brand">
            <div className="brand-mark" aria-hidden="true">
              <span className="brand-mark__inner">EFW</span>
            </div>
            <div className="brand-text">
              <div className="brand-text__title">embed-ldr</div>
              <div className="brand-text__sub">升级包工具</div>
            </div>
          </div>

          <nav className="sidebar__nav" aria-label="功能导航">
            {NAV_ITEMS.map((item) => {
              const isActive = activeTab === item.id;
              const isDimmed =
                productionLock && (item.id === "merge" || item.id === "esi");
              return (
                <button
                  key={item.id}
                  type="button"
                  className={[
                    "nav-item",
                    isActive ? "is-active" : "",
                    isDimmed ? "is-dimmed" : "",
                  ]
                    .filter(Boolean)
                    .join(" ")}
                  onClick={() => setActiveTab(item.id)}
                >
                  <span className="nav-item__icon">{item.icon}</span>
                  <span className="nav-item__label">{item.label}</span>
                  {item.badge && (
                    <span className="nav-item__badge">{item.badge}</span>
                  )}
                </button>
              );
            })}
          </nav>

          <div className="sidebar__footer">
            {productionLock && (
              <div className="sidebar-lock-pill">
                <IconLock size={12} />
                <span>产线只读已锁定</span>
              </div>
            )}
            <div className="sidebar__version mono">
              {appInfo
                ? `v${appInfo.appVersion} · ${appInfo.efwSpecVersion}`
                : "v0.1.0 · EFW v2"}
            </div>
          </div>
        </aside>

        {/* Main Workspace Column */}
        <div className="workspace">
          <header className="topbar">
            <div className="topbar__titles">
              <h1 className="topbar__title">{currentNav.label}</h1>
              <p className="topbar__subtitle">{currentNav.subtitle}</p>
            </div>

            <button
              type="button"
              role="switch"
              aria-checked={productionLock}
              className={`lock-switch ${productionLock ? "is-on" : ""}`}
              onClick={handleToggleProductionLock}
              title="开启后将隐藏私钥和参数编辑，锁定当前机型模板并聚焦产线放行核验"
            >
              <span className="lock-switch__icon">
                {productionLock ? (
                  <IconLock size={14} />
                ) : (
                  <IconUnlock size={14} />
                )}
              </span>
              <span className="lock-switch__label">产线只读模式</span>
              <span className="lock-switch__track" aria-hidden="true">
                <span className="lock-switch__thumb" />
              </span>
            </button>
          </header>

          <main className="main-scroll">
            <div className="main-inner">
              <div className="tab-pane" hidden={activeTab !== "pack"}>
                <PackView
                  profiles={profiles}
                  activeProfileId={activeProfileId}
                  onSelectProfile={(id) => setActiveProfileId(id)}
                  onOpenProfileModal={(editId) => {
                    setProfileModalEditId(editId);
                    setProfileModalOpen(true);
                  }}
                  onDeleteProfile={handleProfileDeleted}
                  onSaveConfigAsProfile={handleSaveConfigAsProfile}
                  productionLock={productionLock}
                  prefillSii={prefillSii}
                  onInspectEfw={handleInspectEfw}
                />
              </div>

              <div className="tab-pane" hidden={activeTab !== "inspect"}>
                <InspectView
                  profiles={profiles}
                  activeProfileId={activeProfileId}
                  productionLock={productionLock}
                  externalEfw={externalEfw}
                />
              </div>

              <div className="tab-pane" hidden={activeTab !== "merge"}>
                <MergeView productionLock={productionLock} />
              </div>

              <div className="tab-pane" hidden={activeTab !== "esi"}>
                <EsiView
                  productionLock={productionLock}
                  onSendToPackSii={handleSendToPackSii}
                />
              </div>
            </div>
          </main>
        </div>

        <ProfileModal
          open={profileModalOpen && !productionLock}
          profiles={profiles}
          initialEditId={profileModalEditId}
          onClose={() => setProfileModalOpen(false)}
          onSaved={handleProfileSaved}
          onDeleted={handleProfileDeletedFromModal}
        />
      </div>
    </DragDropProvider>
  );
}

export default App;
