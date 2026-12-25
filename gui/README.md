# embed-ldr 升级包工具（纯原生 Rust 单页面桌面 GUI）

基于 **纯 Rust（`eframe` / `egui` + `glow`）** 打造的轻量级跨平台桌面工具，零 WebView、零 Node.js/JS 前端、无需安装 Python，单文件开箱即用。

采用 **无页签、弹性自适应、零通知跳动** 的单页面布局：默认打开即聚焦「生成升级包」，所有临时提示与校验信息统一收拢在底部固定 `36px` 状态栏，不推挤、不打乱主表单。

所有打包、验包、Ed25519ph 签名/验签、Intel HEX/BIN 合并与 ESI 转 SII 逻辑均由 Rust 原生实现，与 [tools/efw_pack.py](../tools/efw_pack.py)、[tools/fw_merge.py](../tools/fw_merge.py)、[tools/esi2sii.py](../tools/esi2sii.py) 保持逐字节一致。

## 单页面功能

1. **生成升级包（主卡片，默认展开）**
   - 拖入或选择 `.bin` 固件（自动检测同目录 `ecat-efw.json`）→ 填写版本号（支持 `+1` 末位自增）→ 点击 **生成升级包 (.efw)**。
   - 实时预览标准 FoE 文件名并校核 **31 字节上限**；结果直接原地填入固定预留槽，支持静默弹性点击复制文件名 / `SHA-256` 与一键打开目录。
2. **高级设置（折叠）**
   - 50/50 弹性双列配置：机型模板增删（导入/导出 `ecat-efw.json`）、`project_id`、`hardware_id`、硬件版本范围、目标（`MCU` / `FPGA` / `SII` / `EEPROM` / `T0005..TFFFF`，`SII` 含安全确认）、防回滚下限、SOES 空包规避填充、容量上限、输出目录、单次内存 Ed25519ph 私钥签名。
3. **查验 / 解包 (`.efw`，折叠，拖入 `.efw` 自动展开）**
   - 核验双 CRC32、命名一致性、四态签名状态（可选受信公钥与模板核对），支持一键解包 `.bin`。
4. **产线合包 (`.bin` / `.hex`，折叠，拖入 `.hex` 自动展开）**
   - 双向增删镜像段与 32 位写入字（LE/BE），实时绘制弹性 **Flash 地址分布条** 高亮重叠与越界，兼容导入/导出 `ecat-merge.json`，支持导出 `.hex` / `.bin`。
5. **ESI 转 SII (`.xml`，折叠，拖入 `.xml` 自动展开）**
   - 解析 ESI XML 设备列表，导出 `sii.bin`、C 数组头文件，支持与参考 BIN 对拍，并可一键将生成的 `sii.bin` 带入上方生成 `SII` 升级包。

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
