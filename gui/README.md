# embed-ldr 升级包工具（桌面 GUI）

面向 `embed-ldr` 固件升级与产线烧录流程的轻量级原生桌面工具（基于 **Tauri v2 + Rust + React / TypeScript**）。

所有打包、验包、Ed25519ph 签名/验签、Intel HEX/BIN 合并与 ESI 转 SII 逻辑均由 Rust 原生实现，与 [tools/efw_pack.py](../tools/efw_pack.py)、[tools/fw_merge.py](../tools/fw_merge.py)、[tools/esi2sii.py](../tools/esi2sii.py) 保持逐字节一致，无需在目标电脑安装 Python 环境。

## 功能概览

1. **生成升级包（Pack）**
   - 默认 3 步流程：选机型模板（兼容导入/导出 `ecat-efw.json`，拖入 `.bin` 时自动检测同目录 `ecat-efw.json`）→ 拖入纯 App `.bin` → 填版本号（支持一键 `+1`）并生成 `.efw`。
   - 实时预览标准 FoE 文件名并校核 TwinCAT / SOES **31 字节硬上限**。
   - 折叠式高级选项：目标选择（`MCU` / `FPGA` / `SII` / `EEPROM` / `T0005`～`TFFFF`，`SII` 含偶数字节与高危确认）、SOES/SSC 空包规避填充（`foe_packet_size`）、防回滚下限（`min_allow_version` 不可逆提醒）、单次内存 Ed25519ph 签名（私钥绝不持久化，可导出 32B 公钥与 8B `Key ID`）。
   - 生成交付卡：点击弹性复制 TwinCAT FoE 请求名（含 `.efw`）、`SHA-256`、双 `CRC32`、一键在文件管理器中定位，并附 TwinCAT 烧录避坑提示。
2. **查验 / 解包（Inspect）**
   - 拖入 `.efw` 立即核验双 CRC32、磁盘文件名与包头一致性、四态签名徽章（未签名 / 已签名未验公钥 / 公钥验签通过 / 验签失败），并支持一键解包 `.bin`。
   - 顶栏可切换 **产线只读模式**：隐藏私钥与参数编辑，锁定机型模板与受信公钥，给出大号 **绿灯放行 / 红灯拦截** 结论。
3. **产线合包（Merge）**
   - 兼容导入/导出 `ecat-merge.json`，支持双向增删 `.bin` / `.hex` 段与 32 位写入字（LE/BE 切换）。
   - 实时绘制 **Flash 地址空间分布图**，直观高亮地址重叠或容量越界，一键导出稀疏 `.hex` 和/或平铺 `.bin`。
4. **ESI 转 SII（进阶）**
   - 解析 EtherCAT ESI XML 设备列表，生成 SII EEPROM `.bin`、C 数组头文件（`g_ecat_sii_image[]`），支持与实板/TwinCAT 读出 BIN 进行逐字节或语义对拍；生成的 `sii.bin` 可一键带入首页打包 `SII` 升级包。

## 本地开发与构建

前置条件：Node.js + `pnpm`、Rust 工具链（`rustc` / `cargo`）。

```bash
cd gui
pnpm install

# 启动桌面开发模式（单实例防多开）
pnpm tauri dev

# 静态类型检查与前端构建
pnpm run check
pnpm run build

# 运行 Rust 逐字节交叉回归测试（比对 tools/*.py 与 tests/fixtures/efw-v2-ed25519ph-monocypher.efw）
cd src-tauri && cargo test

# 构建当前平台原生桌面安装包（macOS .app/.dmg，Windows .msi/.exe）
cd .. && pnpm tauri build
```
