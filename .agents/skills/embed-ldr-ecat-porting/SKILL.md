---
name: embed-ldr-ecat-porting
description: embed-ldr 嵌入式 EtherCAT 从站 FoE 固件升级库的移植检查清单。涵盖本地分区与目标存储驱动、Cortex-M 启动交接注意事项、SOES/SSC 接入边界、Keil ARMCC 5.05 / TwinCAT 联调及需按具体芯片和协议栈核实的限制。
---

# ECAT 固件升级库移植流程

按本流程逐关完成移植。每关记录输入、操作、产物、验收证据和失败定位；不能用编译或宿主测试替代 SSC/SOES、主站及实板验证。所有芯片、ESC、协议栈和分区参数都以目标项目实测与配置为准。

## 执行顺序

1. 建立基线、环境清单、Git SHA、改动记录及恢复备份。
2. 验证原硬件访问和原应用运行；没有硬件时将此关标为待验证。
3. 根据协议栈类型和现有工程/新建工程选择配置路径，核对 Boot/App 邮箱、FoE、身份与设备描述。
4. 隔离生成协议栈产物，检查配置、回调、PDO、邮箱、ESI，并审阅生成前后差异。
5. 接入核心和目标驱动，先确认同步路径；异步路径必须同时接通核心会话、SSC BUSY/重试和主循环 poll。
6. 核对 Boot/App 链接布局、启动交接和 map 文件。
7. 生成并检查 EFW 包，安装固件与设备描述，区分 FoE 下载、ESI 文件和 ESC EEPROM 操作。
8. 在目标主站和实板执行验收，记录版本、SHA、包 hash、响应、耗时和异常恢复结果。

具体操作、输入输出、逐关验收、SSC 工具自动化和故障定位见 [完整移植流程](references/workflow.md)。核心 API 与启动注意事项见下文保留的技术参考部分。

### 协议栈与异步状态边界

- SOES 与 Beckhoff SSC 的回调、邮箱和结束包行为不同；只按仓库示例配置不能证明目标版本相同。
- 同步核心路径在目标驱动回调内执行存储操作，须测量最坏耗时。
- SSC 异步模式必须用 `bDataFollowing` 判定结束，并在 pending 时保留同一包；只有持久化、回读校验和提交完成后才能确认末包。不得把门控或 target runner 单独当作完整异步升级。
- 宿主契约通过、源码静态核对、历史板测和本次实板结果分别记录。未知或未执行项目保持“待验证”。

---

## 技术参考

---

## 1. 核心架构与设计规范

移植时应先确认以下核心行为及其适用边界：

1. **无动态内存的核心实现**：FoE 升级状态机与容器解析核心使用纯 C99 且不调用动态内存分配。移植层和协议栈仍需自行管理各自的资源；实际 RAM/Flash 占用需在目标工具链上测量；
2. **单一权威目标注册表与静态 ABI 防护**：固件（`ECAT_TARGET_TYPE_FIRMWARE`）与普通数据（`ECAT_TARGET_TYPE_DATA`）目标统一在单个 `ecat_target_registry_t` 中注册，支持 `1..65535` 任意非零稀疏目标 ID（`1..4` 规范名为 `MCU`/`FPGA`/`SII`/`EEPROM`，`5..65535` 唯一规范名为大写四位十六进制 `T0005`～`TFFFF`），总槽位数受 `ECAT_TARGET_REGISTRY_MAX_BLOCKS` 静态限制。公开头内建编译期 ABI 链接符号（`ecat_target_registry_abi_v2_...`、`ecat_foe_config_abi_v3_...`），若覆盖容量或配置宏，所有编译单元须使用完全一致的宏定义，否则链接期将有意报错阻断混链。在 GCC/Clang 下该检查使用 `__attribute__((used, retain))`（或 `used`），在 Keil ARM Compiler 5（`__CC_ARM`）下使用 `__attribute__((used))`（生成 `__tagsym$$used` 标记供 `armlink --remove` 保留段），在 IAR 下使用 `__root`；接入时应在开启 `armlink --remove`（或 `-Wl,--gc-sections`）后，分别实测“配置一致链接通过”和“故意错配 Target Registry 容量 / FoE Core 缓冲大小均因 ABI 符号未定义而链接失败”。
3. **写入范围由本地分区配置决定**：升级核心不使用 FoE 请求或固件头提供的物理写地址。目标驱动仍必须校验本地分区范围、偏移加法溢出及介质约束；正确配置和边界检查是防止越界写入的必要条件，不等于固件真实性验证；
4. **先失效、校验后提交**：在擦除目标镜像前将其有效状态置为无效；仅在接收完成且流 CRC 与介质回读 CRC 一致、启用验签时签名也验证通过后提交。实际掉电安全性取决于目标驱动和元数据写入设计。

---

## 2. EtherCAT 状态机 (ESM) 权责与状态划分准则

带独立 Bootloader 的设备应明确 Bootloader 与 APP 各自负责的 EtherCAT 状态、邮箱服务和复位/交接方式。具体状态迁移取决于 ESC、协议栈配置及设备架构；以下只是需要移植者核实的设计选项，不是 EtherCAT 或本库强制的统一状态模型：

```text
               +-------------------------------------------------------+
               |                  INIT (初始化状态)                    |
               |            [按产品定义交接与归属]                     |
               +-------------------------------------------------------+
                       |                                       ^
        主站发起升级   |                                       | 升级成功切回
        (跳进 Boot)    v                                       | 或复位新固件
               +-----------------------+                       |
               |    BOOT (引导状态)    |                       |
               | [示意：Bootloader 提供 FoE] | --------------------+
               | (FoE 升级仅在此态运行)|
               +-----------------------+

                       |
         正常运行启动  | (Bootloader 校验通过后跳转进入 APP)
                       v
               +-------------------------------------------------------+
               |           PRE-OP -> SAFE-OP -> OP (运行状态)           |
               |              [示意：APP 运行态]                       |
               |     (过程数据 PDO、应用 CoE 与电机控制仅由 APP 维护)  |
               +-------------------------------------------------------+
```

### 2.1 状态权责归属规范
1. **INIT 态（初始化态）—— 按产品设计交接**：
   - 系统冷启动或硬件复位后的初始状态；
   - 若产品通过复位进入 Bootloader，可使用目标 MCU 确认过的备份域/Retention RAM 标志或其他平台机制传递请求；标志应带版本/完整性校验，并在安全的时机清除；
   - 升级后的复位或 ESM 迁移顺序必须结合协议栈与 ESC 的实际行为定义并验证，不假定 Bootloader 总能直接捕获 `BOOT -> INIT`；
2. **BOOT 态（Bootstrap 引导态）—— 停留、退出与封禁**：
   - 若设备把 FoE 下载限制在 BOOT/Bootstrap 态，Bootloader 必须按所用协议栈和 ESC 的状态机契约提供相应邮箱服务；其他状态下是否启用 FoE 由产品和协议栈配置决定；
   - **BOOT 状态停留与退出**：FoE 末包完成校验、写入和应答后，从站应继续停留在 `BOOT` 状态，等待主站主动请求 `BOOT → INIT` 后再复位/启动有效 APP，避免从站定时自行退出，以兼容多文件连续下载及 SOEM 等主站流程；
   - **封禁误切 PRE-OP / OP**：对于由 APP SSC 工程裁剪出来的 Bootloader，应在 `INIT_2_PREOP`（及对应状态入口）明确返回 `ALSTATUSCODE_INVALIDALCONTROL (0x0011)`，防止 APP 损坏或留守 Bootloader 期间主站误将 Bootloader 切入 `PRE-OP` 或 `OP`；
   - 若产品将 BOOT 态交给独立 Bootloader，通常只启用升级所需的邮箱服务；是否挂载其他对象由产品架构决定；
3. **PRE-OP / SAFE-OP / OP 态 —— 按产品定义与交接入口检查**：
   - 过程数据（PDO）通信、SyncManager 同步、应用层 CoE 字典以及电机控制逻辑通常由 APP 实现；若产品有不同划分，必须在协议栈接入设计中明确；
   - **检查 App 的 `INIT_2_BOOT` 交接入口**：当 APP 将 `BOOTSTRAPMODE_SUPPORTED` 和 `FOE_SUPPORTED` 关闭、仅保留软复位交接入口时，Beckhoff SSC 重新生成代码可能会将该分支覆盖为 `ALSTATUSCODE_BOOTNOTSUPP`。必须在构建或打包发布前校验实际参与构建的 `INIT_2_BOOT` 交接分支；若入口丢失，应立即报错并阻止发布升级包；
   - Bootloader 是否支持其他 ESM 状态由产品架构决定；不能把本示意图当作协议栈自动交接的保证。

### 2.2 FOC / 电机控制从站安全下电联动规范
在伺服驱动器与 FOC 等设备中，升级入口和复位前动作必须遵循产品安全分析及驱动器硬件设计。是否禁能 PWM、如何处理 STO/制动器、是否保存运行状态及状态迁移顺序都属于设备级决策；本库不能替设备规定这些安全动作。不得未经安全审查就把运行参数写入非易失存储或改变执行器状态。

---

## 3. Bootloader 引导判定与跳转 APP 规范

为了防止固件损坏导致单片机变砖或跳转后发生 HardFault 跑飞，Bootloader 在上电启动时必须执行严密的三路分支裁决，并在执行跳转前完成深度外设与中断清理。

### 3.1 启动三路分支裁决流程
上电复位后，Bootloader 按以下顺序裁决执行分支：
- **分支 A（升级请求进入）**：检查 Retention RAM 或 RTC 备份寄存器中的有效“升级请求”标记。若存在，**留在 Bootloader** 启动从站协议栈等待主站下发固件；仅在 Bootloader 已可靠接管升级服务后，才按产品定义清除该请求标记；
- **分支 B（正常固件引导）**：若无升级请求，则对 APP 分区执行 3.2 节所列检查。全部检查通过后，跳转进入 APP 运行；
- **分支 C（固件损坏自愈留守）**：若检查发现固件有效标记失效、堆栈指针越界或入口向量非法（例如新板空片或上次升级中途断电），**严禁跳转，强制留在 Bootloader**，启动协议栈等待主站修复。

### 3.2 Cortex-M 跳转前检查与现场清理
以下仅为 Cortex-M 检查项；其他 CPU 架构必须使用其自己的启动和跳转规则。向量表地址、可用 SRAM 区间、栈对齐、外设清理以及中断状态都必须依据具体 MCU 参考手册和启动代码确认：

1. **固件有效标记检查 (Valid Magic)**：
   - 读取 Flash 指定元数据区的标志字（如 `APP_FLASH_VALID_MAGIC`）；
   - 确认固件在升级末尾已被完整提交；若标记为无效（`APP_FLASH_INVALID_MAGIC`），拒绝跳转；
2. **主堆栈指针 (MSP) 合法性检查**：
   - 读取 APP 向量表第 0 个字（`*(uint32_t *)APP_FLASH_BASE_ADDR`），即 APP 的初始栈顶地址；
   - 检查该地址是否落在该具体器件允许作为 MSP 的 SRAM 区间，并满足栈对齐要求。不同 SRAM 区块可能有不同总线/用途限制；不能用一个 STM32 地址范围代表整个系列；
3. **复位入口向量 (Reset_Handler) 合法性检查**：
   - 读取 APP 向量表第 1 个字（`*(uint32_t *)(APP_FLASH_BASE_ADDR + 4)`），即 APP 的执行入口地址；
   - 检查该地址是否落在 APP 分区的有效 Flash 地址区间内，且最低位必须为 1（ARM Thumb 模式标识）；
4. **系统外设与中断现场清理 (De-init)**：
   - 调用 `__disable_irq()` 关闭全局中断；
   - 关闭 Bootloader 期间启用的所有硬件外设（SPI、PDI 控制器、定时器、DMA、串口调试口等），将相关 GPIO 恢复为默认输入态；
   - ESC 是否需要保持供电、复位或重新初始化取决于电路连接及期望的 EtherCAT 重启行为；必须按板级设计验证，不能通用规定“绝不触碰复位脚”；
   - 按目标 MCU 实现的 IRQ 数量，使用 NVIC `ICER` 禁用外部中断、使用 `ICPR` 清除挂起状态；`ISER` 是置使能寄存器，不能用来清除使能位；
   - 关闭并清零 SysTick 滴答定时器；
   - 在跳转前按具体 MCU 要求配置向量表基址；需要时还应再次校验镜像或签名；升级请求标志的清除时机按 3.1 节和产品启动设计处理；
   - **不得**在普通 C 函数中调用 `__set_MSP(app_msp)` 后再执行 `app_entry()`。切换 MSP 后，编译器生成的函数调用、栈帧和返回路径可能使用新栈或尝试返回 Bootloader；应由目标专用、不可返回的汇编启动桩原子完成 MSP 设置和分支（例如在寄存器中准备 MSP/Reset_Handler 后执行 `MSR MSP, ...` 与 `BX ...`），并按具体内核设置 CONTROL、栈限制寄存器等状态。

### 3.3 Bootloader 工程物理独立性及 APP 配合要求
1. **Bootloader 工程物理独立性**：Bootloader 必须自行维护完整的 `Core/`（GPIO、FSMC、RCC 等）、启动汇编及 ESC Port 层。检查工程源文件和 Include Paths，**严禁**跨目录引用 APP 工程的 `Core/`，确保 APP 经 CubeMX 增删外设或重新生成代码后，Bootloader 仍可完全独立构建；
2. **链接脚本对齐**：APP 工程的链接脚本（Linker Script，如 `.ld` 或 `.sct`）中，FLASH 的起始地址必须与 Bootloader 定义的 `APP_FLASH_BASE_ADDR` 保持一致，预留出 Bootloader 所占的物理扇区；
3. **向量表重定位**：若目标使用可重定位向量表，应在启动代码启用中断前设置向量表地址；在 `main()` 设置可能太晚；
4. **ESC 复位策略**：APP 对 ESC 复位脚的处理应与板级电路、ESC 初始化和预期链路恢复行为一致。

### 3.4 硬件看门狗 (IWDG) 跨阶段生命周期协同
1. **硬件差异**：许多 MCU 的独立看门狗在启动后不能停止或只能通过特定复位停止；按目标芯片参考手册确认，不能泛化到所有 Cortex-M 器件；
2. **Bootloader 擦写期喂狗**：Flash 大扇区擦除时间可达数百毫秒甚至数秒。驱动中若有大范围擦写，必须在分段擦除循环中显式插入喂狗调用，避免因总线冻结或通信等待导致看门狗超时复位；
3. **APP 启动初期接管**：Bootloader 跳转后，APP 的启动代码会先执行 C 运行时初始化，再到达 `main()`；若看门狗超时可能短于这段时间，应在目标启动汇编中安排可行的喂狗策略，或调整 Bootloader/APP 交接设计。不要假设 `main()` 第一行能覆盖 C 运行时之前的延迟，也不要假设 IWDG 可重新配置。

### 3.5 SRAM 内存边界规划与脏数据隔离
1. **RAM 空间划分**：
   - Bootloader 与 APP 是否共享 SRAM、哪些区块跨复位保留，都由 MCU 和启动配置决定。若用 `.noinit` 或备份域传递引导参数，应确认复位/掉电保持语义，并加入版本、完整性校验和失效处理；不能假设普通 SRAM 在掉电后保留；
2. **堆栈指针重设**：由目标专用、不可返回的汇编跳转桩将 MSP 设置为 APP 向量表首字的值并直接分支到 Reset_Handler；不要在切换 MSP 后继续执行普通 C 调用链；
3. **防止残留脏变量**：APP 链接脚本必须将自身的 `.bss` 段清零，避免 Bootloader 运行期间留在 RAM 中的变量数据干扰 APP 运行。

---

## 4. 目标存储 Flash 驱动生命周期与契约

用户通过 `ecat_target_desc_t` 将固件目标注册进 `ecat_target_registry_t`（`type = ECAT_TARGET_TYPE_FIRMWARE`，填写 `target_id`、`max_size`、`write_unit`）。对接同步目标存储驱动时，在 `driver.fw_ops` / `driver.user_ctx` 中按 `ecat_foe_target_driver_t` 接口实现所需回调（参考 `examples/bootloader_soes/bootloader_flash_driver.c`）；对接异步固件目标时，置 `asynchronous = true` 并在 `driver.fw_async_ops` / `driver.fw_async_user_ctx` 中实现 `ecat_foe_target_async_ops_t`。启用防回滚时还必须实现联合提交回调；不要把示例驱动当成已经验证的真实板级实现。

```text
  [WRQ 通过] -> 接收并校验完整固件头（包括启用时的防回滚检查）
                   |
                   v
               drv->init()
                   | (成功)
                   v
               drv->invalidate()  [清除原有有效标记]
                   |
                   v
    [数据分块] -> drv->erase_to()    [按写入进度向上对齐擦除扇区]
                   |
                   v
               drv->write()       [写入数据至本地基地址偏移处]
                   |
                   v
    [传输结束] -> core 调用 drv->read()，由核心计算回读 CRC32
                   |
                   +---> (CRC32 一致且启用时验签通过) -> 提交镜像与必要的版本下限
                   |
                   +---> (校验失败/中途异常) -> drv->abort()    [保持无效标志]
```

### 4.1 关键契约细则
1. **`init()` 失败清理边界**：同步路径下初始化返回非零失败时，驱动自行清理资源，核心机不调用 `abort()`。异步固件路径下默认（`async_safe_session_abort = false`）当 `start(INIT)` 立即返回 `FAILED` 时同样由驱动自行回滚半成品资源、框架不调用 `abort_session()`；仅当驱动显式声明 `async_safe_session_abort = true`（承诺尚未执行 `invalidate` 前调用 `abort_session` 绝不破坏旧有效镜像）时，框架才会在 `INIT` 立即失败时统一调用一次 `abort_session()`；
2. **`init()` 成功后异常恰好调用一次 `abort()`**：驱动一旦初始化成功，后续任何阶段失败（擦除、写入、校验或主站中止），核心机调用且仅调用一次 `abort()` 恢复外设安全态；
3. **`invalidate()` 早于擦除执行**：在擦除任何物理扇区前先清除有效标记，防止中途掉电时留下被破坏却带有有效标记的固件；
4. **`erase_to()` 按需推进**：根据写入进度向上按扇区粒度对齐擦除，未执行 `invalidate` 前拒绝擦除，避免一次性全片擦除耗时过长；
5. **本地分区配置强制裁决**：具体驱动应使用本地配置的分区基址加相对 `offset`，并检查加法溢出及分区边界；`APP_FLASH_BASE_ADDR` 仅是 MCU 示例中的名称，不适用于所有目标（例如 FPGA 外存或 EEPROM）。不得采用 FoE 报文提供的物理写地址。
6. **防回滚联合提交**：防回滚默认关闭。开启后，目标驱动必须按当前接口实现 `finalize_with_version_floor()`，将镜像激活与单调不减的版本下限作为可断电恢复的事务提交；仅依次写入两个标志不满足契约。应在真实硬件上对事务各阶段注入断电，验证启动恢复；宿主模拟不能证明板级掉电安全。

### 4.2 Flash 物理写入对齐与 ECC 陷阱规避
1. **写入粒度**：编程宽度、地址对齐、ECC word 大小和重复编程限制因具体料号、供电/编程模式及 Flash bank 而异。驱动必须依据目标器件的数据手册、参考手册和厂商库定义实现对齐；不要把 STM32F4/G4/H7 整个系列概括为固定字节宽度。例如 STM32H7 不同子系列的 Flash word/ECC 粒度并不相同；
2. **重复编程限制**：部分带 ECC 的 Flash 不允许同一编程单元在一次擦除周期内重复编程，可能导致编程失败、ECC 错误或数据不可靠。按具体器件手册和厂商 API 实现；驱动应跟踪擦除与写入粒度，避免未经支持的重复编程。

---

## 5. 协议栈接入模式深度剖析 (SOES vs SSC)

根据项目采用的 EtherCAT 从站协议栈，选择对应的适配方案：

### 5.1 Simple Open EtherCAT Slave (SOES) 接入规范
- **适配层源码**：`src/adapters/ecat_foe_soes.c` 与 `include/ecat_foe_soes.h`；
- **统一会话与生命周期**：依次初始化 `ecat_target_registry_t`（注册目标描述符）、固件核心 `ecat_foe_core_init`（`cfg.registry = &registry`）与 `ecat_transfer_init(&transfer, &registry, &core)`，再调用 `ecat_foe_soes_init` 并通过 `ecat_foe_soes_bind_transfer` 绑定；未绑定时请求会被拒绝。`foe_cfg->files[]` 中的动态文件名指针指向 `ecat_foe_soes_adapter_t.synced_filenames` 内部缓冲，适配器实例生命周期必须覆盖 `foe_cfg->files[]` 的整个访问期。核心注册表允许混合定义同步与异步目标，但原生 SOES 为纯同步模型，命中异步目标的 FoE 请求会在前置钩子处直接以 `0x8001 (NOTFOUND)` 拒绝。
- **接入架构**：**前后置邮箱嗅探与中和钩子架构**：
  1. `ecat_foe_soes_pre_process_hook`：在 SOES 协议栈处理前嗅探接收邮箱中的 WRQ，并对核心状态与驱动无副作用地预检文件名和元数据；钩子会暂存 WRQ，并临时调整 SOES 文件表条目/计数以路由请求，随后由后置流程恢复文件计数；
  2. `ESC_foeprocess()`：SOES 原生进程处理，校验密码与 BOOT 态并排队响应；
  3. `ecat_foe_soes_post_process_hook`：检查输出槽位，若核心机激活失败或检测到槽位异常，就地改写为标准 0x8000 错误码并注入复位函数（`FOE_init`）自愈，规避原生 SOES 无 WRQ 回调的缺陷。
- **输入帧安全边界**：传给前置钩子的必须是 SOES 实际读取的输入槽位和真实接收长度；若返回 `ECAT_FOE_SOES_ERR_UNSAFE_DISPATCH`，不得调用 `ESC_foeprocess`，应中止活跃会话、按配置复位 FoE，由邮箱所有者丢弃输入并按设备策略恢复。其他 WRQ 预检拒绝仍交给 SOES 返回协议错误；不得假设上游邮箱长度校验已经执行。
- **调度要求**：SOES 协议栈及其前后置钩子非多线程安全，**必须在同一执行流或关中断临界区中串行原子执行**，严禁多任务并发调用。

### 5.2 Beckhoff Slave Stack Code (SSC) 接入规范
- **适配层源码**：`src/adapters/ecat_foe_ssc.c` 与 `include/ecat_foe_ssc.h`；
- **FoE 密码**：SSC 适配器检查本地预期密码，默认值为 0；如需非零密码，须在接收 WRQ 前配置并在目标 SSC 与 TwinCAT 上联调。FoE 密码不是密码学固件认证。
- **运行模式**：
  1. **同步模式**：依次初始化 `ecat_target_registry_t`、`ecat_foe_core_t`（`cfg.registry = &registry`）与 `ecat_transfer_t`，调用 `ecat_foe_ssc_init` 后通过 `ecat_foe_ssc_bind_transfer` 绑定同一个管理器；`ecat_foe_ssc_on_data` 经管理器调用同步目标驱动。须测量目标驱动最坏耗时及主站/协议栈限制；
  2. **异步路径**：在 `ecat_target_registry_t` 中为异步固件目标配置 `asynchronous = true` 与 `driver.fw_async_ops` / `driver.fw_async_user_ctx`，初始化 `ecat_foe_core_t` 与 `ecat_transfer_t`，用 `ecat_foe_core_async_init` 建立静态缓冲会话，并用 `ecat_transfer_init_async_firmware(&transfer, &session)` 绑定且配置独立传输暂存区。先初始化 SSC adapter，再用 `ecat_foe_transport_async_ops()` 和 `&adapter.transport` 初始化 gate，最后通过 `ecat_foe_ssc_bind_transfer` 绑定管理器。SSC DATA handler 传入真实 `bDataFollowing`，主循环周期调用 `ecat_foe_ssc_on_main_loop`。pending 包只在相同包重试时确认；结束包须等回读 CRC 与 finalize 成功。该路径有宿主契约测试，真实 SSC 与板侧行为仍需实测。

### 5.3 ESC 芯片与 Mailbox SyncManager 配置生命周期管理
1. **按状态核实 Mailbox/SyncManager 配置**：
   - BOOT 与 PRE-OP / SAFE-OP / OP 状态下的邮箱大小、地址和 SyncManager 分配由 ESC、协议栈及设备描述配置决定，不能假定 BOOT 邮箱固定为 1024 字节或状态切换时必然缩减；
   - 分别核对 Bootloader 与 APP 使用的 ESC 内存布局，并确认 FoE 请求/响应容量与过程数据区域不冲突；
2. **EEPROM (SII) 保护与扩展目标**：
   - 本库支持将 `1..65535` 任意非零 FoE 固件目标映射到本地注册的存储分区（`1..4` 为 `MCU`/`FPGA`/`SII`/`EEPROM`，`5..65535` 为 `T0005`～`TFFFF`；`efw_pack.py --foe-packet-size` 的双字节 `0xFF` 尾对齐仅作用于 `target_id == 3` 的 `SII` 目标）。SII/ESC 配置 EEPROM 是否开放为升级目标必须显式设计和启用；不要把修改 SII 配置与 MCU 固件 FoE 下载混为一谈，误写 SII 可能导致从站配置异常。

---

## 6. 关键技术暗坑与避坑指南 (Critical Pitfalls)

### 避坑 1：异步 BUSY/重试必须按主站实测配置

> [!WARNING]
> `BUSY`/重试间隔与总超时取决于主站实现和配置。不要把特定环境观察到的重试周期或总耗时当作 FoE 协议的通用保证；在目标主站、版本和配置上记录实际响应及超时。

**TwinCAT 实机观测（用户报告，特定测试环境）**：一次真实升级中，从站对数据包返回 `BUSY` 后，TwinCAT 约 200 ms 再次发送当前包；这一过程反复发生，整次升级耗时接近 40 秒。这里的 200 ms 是该环境观测到的 TwinCAT 重试间隔，近 40 秒是整次升级耗时，不代表单包超时或所有 TwinCAT 版本/配置的固定行为；具体版本和配置尚未记录。

**与当前仓库代码的关系**：SSC 异步门控在匹配包仍处于 pending 时立即返回初始化时配置的 `busy_foe_code`；它不负责等待 200 ms，重发时序由主站控制。`timeout_ticks` 是单个 pending 操作的超时，不是整次升级的总时限。异步核心状态机可配合 SSC gate 使用；现有 Bootloader 示例仍走同步 SOES 路径。上述实机现象仍是特定用户环境的记录，不能据此推断当前 SSC 回调、BUSY 配置或板级异步行为。

**为什么单片机会陷入无脑回 BUSY 的死锁？**
1. 若已实现并接入异步核心，漏调主循环 poll 会让 pending 操作无法推进；
2. 驱动若持续报告 pending，适配层会继续返回配置的 BUSY，直到完成或超时；
3. SSC gate、异步核心和目标操作 runner 必须全部接通；只初始化其中一个组件不能完成异步 Flash 升级。

**工程解决建议**：
- 对同步驱动使用同步核心路径，并测量回调最长耗时是否符合主站和协议栈时限；不要仅凭“片内 Flash”推断时长。
- 异步核心和 SSC gate 已有宿主集成测试；目标工程仍须验证 BUSY 返回码、重试包身份、poll 调度、超时清理和最终 ACK 时序。

---

### 避坑 2：目标 MCU 的 Flash 擦写执行影响与同步擦除耗时
- **风险**：Flash 擦写期间 CPU、取指、总线仲裁和中断可用性由具体 MCU、bank/dual-bank 配置、执行区域及缓存配置决定；不能仅凭 MCU 系列名称判断一定发生总线冻结。此外，以 STM32F4 APP 起始的 64 KiB 扇区为例，当固件镜像跨入下一个 128 KiB 扇区时，**同步擦除可能占用较长的 FoE 邮箱应答时间**，容易逼近甚至触发主站邮箱超时；
- **对策**：
  1. 避免在单次回调中执行整片擦除，按需调用 `erase_to` 分步擦除小扇区；
  2. 测量最大扇区（如 128 KiB）在同步路径下的最坏擦除耗时，核对主站 FoE 邮箱超时阈值，或直接采用 `embed-ldr` 异步路径（通过 `BUSY` 握手避免长时间阻塞邮箱）；
  3. 查阅目标芯片手册并测量擦写期间的通信/中断行为；只有芯片支持且工程验证需要时，才将相关代码、数据或中断向量放入可执行 SRAM 区；
  4. 在主站支持的范围内配置超时，并以实测最大擦除/写入耗时留出余量。

---

### 避坑 3：SOES 结束包分支需按实际版本核对
- **风险**：仓库所核对的 SOES 源码版本中，某些零长度结束路径对回调错误的处理与短包路径不同；不同版本/分支需重新核对，不能泛称所有“原生 SOES”；
- **对策**：
  1. 若所用协议栈版本确有该差异，可使用 `efw_pack.py --foe-packet-size N` 生成与邮箱载荷匹配的填充文件，并验证最终 DATA 分包确实走预期分支；
  2. 主站端不要仅凭最后一包 ACK 断言固件成功，应在复位前读取从站的应用状态或 CoE 升级结果对象进行二次确认。

---

### 避坑 4：SOES 文件名匹配需核对目标版本
- **风险**：仓库引用的 SOES 版本在特定配置下使用请求长度执行 `strncmp`，可产生短前缀/空名称匹配风险；这不是对所有 SOES 分支的保证；
- **对策**：检查实际使用版本的文件查找实现和配置。若代码使用 `#ifdef FOE_READ_SUPPORTED`，关闭读取应保持宏未定义，而不是定义为 0；文件名唯一性不能替代精确匹配检查。

---

### 避坑 5：完整性校验与安全边界说明
- **风险**：误将 CRC32 视为安全防篡改凭据；
- **事实**：CRC32 仅检测意外损坏，不认证来源；项目/硬件 ID 也不是认证凭据。当前格式支持可选 Ed25519ph 验签，默认关闭。启用时必须配置可信公钥及完整验签回调；核心验证存储回读内容成功后才提交。参考 `docs/spec/efw-format-v0.2.md` 与 `examples/crypto/README.md`；板级密钥保护、启动信任链、实际资源占用及掉电恢复必须自行设计和验证。单分区可能在最终验签前已擦除旧固件。

---

### 避坑 6：EEPROM (SII) 烧录与 FoE 固件升级混淆
- **风险**：在上位机操作时，误将从站 MCU 固件文件下载到 ESC 的 EEPROM 中，造成硬件 SII 数据错乱；
- **对策**：严格区分 TwinCAT 菜单中的 "Write EEPROM" 与 "Download via FoE"。FoE 固件下载必须进入从站的 Online 属性页的 "Bootstrap" -> "Download" 窗口进行操作。

---

## 7. 上位机 (TwinCAT) 实机操作手册与联调配置

以下为需在目标 TwinCAT/从站组合上确认的操作流程示意；菜单名称、Boot 状态入口和设备响应会随 TwinCAT 版本及设备描述变化：

1. **扫描并识别从站**：在 TwinCAT I/O 树中扫描并发现目标从站设备；
2. **切入 Bootstrap (BOOT) 态**：
   - 选中该从站，切换到 **Online** 选项卡；
   - 在 State Machine 区域点击 **Init**，随后点击 **Bootstrap**；
   - 观察 Current State 是否变为 `BOOT`；该状态显示本身不能单独证明 MCU Bootloader 已成功接管，需结合设备日志/状态确认；
3. **打开 FoE 下载对话框**：
   - 在 Online 界面点击 **Download...** 按钮；
   - 选择 `efw_pack.py pack` 生成的有效容器文件（通常为 `*.efw`）；原始 `*.bin` 是打包输入，不能直接当作包含 EFW 头的 FoE 容器上传，除非设备另有明确支持；
   - 在 Edit FoE Name 对话框中输入请求文件名：TwinCAT 的 `Download...` 弹出该对话框时可能默认只填文件名 stem（缺少 `.efw` 后缀），若直接下发缺少 `.efw` 会导致 WRQ 被拒绝。请求名必须符合本地解析规则中的工程名、大写目标名（`1..4` 为 `MCU`/`FPGA`/`SII`/`EEPROM`，`5..65535` 为唯一大写四位十六进制 `T0005`～`TFFFF`）、版本和小写 `.efw` 扩展名，且总长不超过 31 字节（如 `NAC_MCU_V1.0.0.0.efw` 或 `SERVO_DRV_T002A_V1.0.0.0.efw`；工程名对应 `--project-name`，不是数值型 `--project-id`）。两条可用做法：
     1. **上位机手动核对**：在 `Edit FoE Name` 中手动确认并补全完整远端名称（例如 `NAC_MCU_V1.0.0.0.efw`）；
     2. **移植层有界补全**：在移植层 `foe_write()` 入口对无 `.efw` 后缀的请求名做有界拼接补全（同时覆盖已有 `.efw` 后缀直接透传、以及无后缀且总长 `<= 31` 字节时补全 `.efw` 两种情况）。
   - **保留原始 FoE 错误码**：移植层应保留核心/适配器返回的原始 FoE 错误码（例如 `0x8001 (Not Found)`），不要统一覆写为通用错误码，以便实战排查时快速区分文件名/目标未找到故障与程序写入故障；
   - 若从站启用了密码保护，填入对应的十六进制密码（Password）；
4. **监控下载进度**：
   - 点击 OK 开始传输。观察 TwinCAT 状态栏传输进度条；
   - 传输完成后，TwinCAT 会提示下载成功；
5. **切回 INIT 触发系统启动**：
   - 在 State Machine 区域点击 **Init**；
   - 按设备定义执行状态切换或复位；不要假设所有从站都通过捕获 `BOOT -> INIT` 自动启动新 APP。

---

## 8. 固件容灾与高可靠升级模型对比

根据从站硬件资源与可靠性等级要求，可选用两种典型固件部署方案：

| 方案维度 | 单分区留守方案 (In-Place Overwrite) | 双分区回退方案 (A/B Ping-Pong) |
| :--- | :--- | :--- |
| **Flash 资源占用** | 仅需 1 份 APP 容量（适合小 Flash MCU） | 需至少 2 份 APP 容量（适合大容量 MCU） |
| **升级中断影响** | 若目标镜像有效标记能可靠失效，设备可留在 Bootloader 等待重新烧录 | 若仅写入非活动分区且切换逻辑正确，原分区可保留 |
| **回滚能力** | 不提供 APP 镜像回滚；需由 Bootloader 恢复或重新下载 | 只有实现活动分区选择、启动健康判定与回退元数据后，才能自动回滚 |
| **推荐适用场景** | 成本敏感型通用伺服、普通 IO 从站 | 高可用连续生产线、严苛工业现场驱动器 |

---

## 9. 常见问题诊断与排错速查表

| 故障现象 | 根本原因分析 | 工程处置措施 |
| :--- | :--- | :--- |
| **TwinCAT 发送 DATA 后持续重试或超时** | 可能是主站与从站 BUSY/ACK 时序不匹配、异步 poll 未推进、操作超时或 FoE 文件包不匹配 | 记录主站版本、实际 FoE 响应与时间戳、gate 超时及 poll 返回；确认真实主循环持续调用 poll，并验证 SSC 的 BUSY 值与重试行为 |
| **WRQ 阶段直接返回 0x8001 (Not Found)** | 请求文件名中的工程名/目标/版本/扩展名与本地规则不匹配，或目标未启用 | 核对请求文件名是否与打包器输出文件名一致；用 `--project-name` 设置文件名前缀，`--project-id` 是独立的数值型固件元数据，不控制 WRQ 文件名匹配 |
| **数据接收阶段首包返回 0x800B (Program Error)** | 固件头 `hardware_id` 不符、魔数错误、或 Flash `init`/`invalidate` 失败 | 检查硬件板型 ID 配置以及 Flash 存储驱动初始化与擦写函数返回值 |
| **升级提交后设备重启无法运行新 APP (HardFault)** | 可能涉及镜像/分区错误、MSP/Reset_Handler 无效、启动桩或向量表配置不匹配 | 检查本地分区映射、向量内容和目标启动流程；若需重定位 VTOR，应在启动代码启用中断前设置 |
| **升级跳转后 TwinCAT 报从站网口掉线 (Link Down)** | 可能涉及 MCU/ESC 复位、电源、PDI 初始化或链路恢复策略 | 根据原理图和 ESC 接口检查复位/电源/PDI 时序及协议栈重启行为，不预设唯一原因 |
| **Flash 擦写时偶发 HardFault 或数据校验错误** | 可能涉及对齐、bank/ECC 粒度、重复编程、缓存或芯片错误状态 | 对照具体料号手册和厂商 API 检查写入粒度、擦除状态、错误标志及缓存处理 |
| **Bootloader 升级中途设备异常复位重启** | 硬件看门狗 (IWDG) 超时复位 | 在分段擦除与数据处理循环中加入定期喂狗指令 |
