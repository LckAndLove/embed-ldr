# embed-ldr 升级包工具（纯原生 Rust 桌面 GUI）

基于 **纯 Rust（`eframe` / `egui` + `glow`）** 打造的轻量级跨平台桌面工具，零 WebView、零 Node.js/JS 前端、无需安装 Python，单文件开箱即用。

所有打包、验包、Ed25519ph 签名/验签、Intel HEX/BIN 合并与 ESI 转 SII 逻辑均由 Rust 原生实现，与 [tools/efw_pack.py](../tools/efw_pack.py)、[tools/fw_merge.py](../tools/fw_merge.py)、[tools/esi2sii.py](../tools/esi2sii.py) 保持逐字节一致。

## 界面与功能

1. **生成（默认主屏，3 步完成）**
   - 拖入或选择 `.bin` 固件（自动检测同目录 `ecat-efw.json`）→ 填写版本号（支持 `+1` 末位自增）→ 点击 **生成升级包 (.efw)**。
   - 实时预览标准 FoE 文件名并校核 **31 字节上限**；生成后可点击弹性复制文件名或 SHA-256、一键打开所在目录。
   - 所有低频参数均折叠在 **高级设置** 中：机型模板增删（导入/导出 `ecat-efw.json`）、`project_id`、`hardware_id`、硬件版本范围、目标（`MCU` / `FPGA` / `SII` / `EEPROM` / `T0005..TFFFF`，`SII` 含安全确认）、防回滚下限、SOES 空包规避填充、单次内存 Ed25519ph 私钥签名。
2. **查验**
   - 拖入 `.efw` 核验双 CRC32、命名一致性、四态签名状态（可选受信公钥与模板核对），并支持一键解包 `.bin`。
3. **合包**
   - 双向增删 `.bin` / `.hex` 镜像段与 32 位写入字（LE/BE），实时绘制 **Flash 地址分布条** 高亮重叠与越界，兼容导入/导出 `ecat-merge.json`，支持导出 `.hex` / `.bin`。
4. **ESI**
   - 解析 ESI XML 设备列表，导出 `sii.bin`、C 数组头文件，支持与参考 BIN 对拍，并可一键将生成的 `sii.bin` 带入 **生成** 页签打包。

## 本地开发与构建

前置条件：Rust 工具链（`rustc` / `cargo` >= 1.95）。

```bash
cd gui

# 静态检查（零警告）与 Rust / Python 逐字节交叉回归测试
cargo clippy --all-targets -- -D warnings
cargo test

# 运行桌面工具
cargo run

# 构建当前平台发布版单文件
cargo build --release
```
