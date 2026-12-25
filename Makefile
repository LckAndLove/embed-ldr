CC ?= clang
CFLAGS ?= -Wall -Wextra -Werror -std=c99 -pedantic -Iinclude -Itests/stubs -O2
PYTHON ?= python3

# 阶段 A: efw 容器解析测试源码
SRC_EFW = src/ecat_foe_efw.c
TEST_EFW_SRC = tests/test_efw.c

# 阶段 B: 核心升级状态机、目标驱动与 SOES 适配测试源码
SRC_CORE = src/ldr_crc32.c src/adapters/ecat_transfer_file.c src/ecat_foe_efw.c src/ecat_foe_core.c src/adapters/ecat_foe_soes.c src/adapters/ecat_foe_transport.c src/ecat_upgrade_session.c src/ecat_target_registry.c src/ecat_transfer.c src/ecat_foe_core_async.c src/ecat_foe_target_async.c
TEST_CORE_SRC = tests/mock_driver.c tests/test_core.c

# 阶段 C: 真实 SOES 源码宿主独立 Harness 测试源码 (按需检测外部 SOES 源码)
TEST_SOES_HARNESS_SRC = tests/test_soes_real_harness.c
SOES_CFLAGS = $(filter-out -Itests/stubs,$(CFLAGS)) -Wno-zero-length-array -Wno-c11-extensions -Wno-strict-prototypes -Itests/soes_bsp $(if $(SOES_DIR),-I"$(SOES_DIR)",)

# 阶段 D: 宿主机参考示例与驱动模板源码
EXAMPLES_HOST_DEMO_SRC = examples/host_demo/main.c src/ldr_crc32.c src/ecat_foe_efw.c src/ecat_foe_core.c src/ecat_foe_core_async.c src/ecat_foe_target_async.c src/ecat_target_registry.c src/ecat_upgrade_session.c src/ecat_transfer.c src/adapters/ecat_foe_transport.c
EXAMPLES_DRIVER_TEMPLATE_SRC = examples/driver_template/ecat_foe_driver_template.c
EXAMPLES_BOOTLOADER_SRCS = \
	examples/bootloader_soes/bootloader_flash_driver.c \
	examples/bootloader_soes/bootloader_app.c \
	examples/bootloader_soes/bootloader_master_flow.c
EXAMPLES_BOOTLOADER_ALL_SRC = \
	$(EXAMPLES_BOOTLOADER_SRCS) \
	examples/bootloader_soes/test_bootloader_integration.c

# 阶段 E: Beckhoff SSC 适配层抽象契约与 Mock 测试源码 (契约测试桩，非真实 SSC 验证)
SRC_SSC_ADAPTER = src/ldr_crc32.c src/ecat_foe_efw.c src/ecat_foe_core.c src/adapters/ecat_foe_ssc.c src/adapters/ecat_foe_ssc_async.c src/adapters/ecat_foe_transport.c src/ecat_upgrade_session.c src/ecat_target_registry.c src/ecat_transfer.c src/ecat_foe_core_async.c src/ecat_foe_target_async.c
TEST_SSC_SRC = tests/mock_driver.c tests/test_ssc_adapter_mock.c

# Product library source selection; no test stubs are used for this target.
ENABLE_FOE ?= 1
ENABLE_FOE_CORE ?= 1
ENABLE_FILE ?= 0
ENABLE_EFW_PLUGIN ?= 1
ENABLE_RAW_PLUGIN ?= 1
FOE_STACK ?= ssc
UPGRADE_BUILD_DIR ?= build/upgrade
NEUTRAL_LIBRARY_SOURCES = src/ldr_crc32.c src/ecat_upgrade_session.c src/ecat_target_registry.c src/ecat_transfer.c src/ecat_transport_endpoint.c src/ecat_transport_plugin.c src/ldr_format_plugin.c src/ldr_fw_pipeline.c src/ldr_loader.c
UPGRADE_LIBRARY_SOURCES = $(NEUTRAL_LIBRARY_SOURCES)
UPGRADE_EXTRA_CFLAGS =
ifeq ($(ENABLE_RAW_PLUGIN),1)
UPGRADE_LIBRARY_SOURCES += src/plugins/ldr_format_raw.c
endif
ifeq ($(ENABLE_EFW_PLUGIN),1)
UPGRADE_LIBRARY_SOURCES += src/ecat_foe_efw.c src/plugins/ldr_format_efw.c
endif
ifeq ($(ENABLE_FOE_CORE),1)
ifneq ($(ENABLE_EFW_PLUGIN),1)
UPGRADE_LIBRARY_SOURCES += src/ecat_foe_efw.c
endif
UPGRADE_LIBRARY_SOURCES += src/ecat_foe_core.c src/ecat_foe_target_async.c src/ecat_foe_core_async.c
else
UPGRADE_EXTRA_CFLAGS += -DLDR_NEUTRAL_BUILD=1
endif
ifeq ($(ENABLE_FILE),1)
UPGRADE_LIBRARY_SOURCES += src/adapters/ecat_transfer_file.c
endif
ifeq ($(ENABLE_FOE),1)
UPGRADE_LIBRARY_SOURCES += src/adapters/ecat_foe_transport.c
ifeq ($(FOE_STACK),soes)
UPGRADE_LIBRARY_SOURCES += src/adapters/ecat_foe_soes.c
UPGRADE_STACK_CFLAGS = -Wno-zero-length-array -Wno-c11-extensions -Wno-strict-prototypes
else
UPGRADE_LIBRARY_SOURCES += src/adapters/ecat_foe_ssc.c src/adapters/ecat_foe_ssc_async.c
endif
endif

BUILD_DIR ?= build
OVERWRITE ?= 0
SOES_DIR ?=
SOES_HASH_STRICT ?= 0
MONOCYPHER_DIR ?=
PDF_SOURCES_DIR ?= $(HOME)/ecat-sources
PDF_FILE ?= $(PDF_SOURCES_DIR)/00001909A.pdf

.PHONY: all build clean test test-asan test-soes test-bootloader test-monocypher test-examples test-ssc-async test-target-async test-core-async test-sentinels vectors check-quotes check-pdf-quotes gen-pdf-table

all: test

# 可选本地构建目标：生成调试二进制至 $(BUILD_DIR)/ 并写入归属证明清单
build:
	@mkdir -p $(BUILD_DIR)
	@if [ "$(OVERWRITE)" = "1" ]; then \
		$(PYTHON) tools/safe_build.py check --build-dir $(BUILD_DIR) --files test_runner_efw test_runner_core --overwrite; \
	else \
		$(PYTHON) tools/safe_build.py check --build-dir $(BUILD_DIR) --files test_runner_efw test_runner_core; \
	fi
	$(CC) $(CFLAGS) -o $(BUILD_DIR)/test_runner_efw $(SRC_EFW) $(TEST_EFW_SRC)
	$(CC) $(CFLAGS) -o $(BUILD_DIR)/test_runner_core $(SRC_CORE) $(TEST_CORE_SRC)
	@$(PYTHON) tools/safe_build.py record --build-dir $(BUILD_DIR) --files test_runner_efw test_runner_core
	@echo "  [BUILD] 本地调试二进制已生成至 $(BUILD_DIR)/ 并完成归属登记"

.PHONY: build-upgrade test-upgrade-build
build-upgrade:
	@case "$(ENABLE_FILE)" in 0|1) ;; *) echo "Invalid ENABLE_FILE"; exit 1 ;; esac
	@case "$(ENABLE_EFW_PLUGIN)" in 0|1) ;; *) echo "Invalid ENABLE_EFW_PLUGIN"; exit 1 ;; esac
	@case "$(ENABLE_RAW_PLUGIN)" in 0|1) ;; *) echo "Invalid ENABLE_RAW_PLUGIN"; exit 1 ;; esac
	@case "$(ENABLE_FOE_CORE)" in 0|1) ;; *) echo "Invalid ENABLE_FOE_CORE"; exit 1 ;; esac
	@case "$(ENABLE_FOE):$(ENABLE_FOE_CORE):$(FOE_STACK)" in 0:*|1:1:ssc|1:1:soes) ;; *) echo "Invalid ENABLE_FOE/ENABLE_FOE_CORE/FOE_STACK"; exit 1 ;; esac
	@mkdir -p "$(UPGRADE_BUILD_DIR)"
	@$(PYTHON) tools/safe_build.py check --build-dir "$(UPGRADE_BUILD_DIR)" --files libecat_upgrade.a
	@TMP_LIBRARY_DIR=$$(mktemp -d /tmp/ecat_upgrade_library_XXXXXX) && \
	trap 'rm -rf "$$TMP_LIBRARY_DIR"' EXIT INT TERM && \
	for source in $(UPGRADE_LIBRARY_SOURCES); do \
		object="$$TMP_LIBRARY_DIR/$$(basename "$$source" .c).o"; \
		$(CC) $(filter-out -Itests/stubs,$(CFLAGS)) $(UPGRADE_EXTRA_CFLAGS) $(UPGRADE_STACK_CFLAGS) $(if $(SOES_DIR),-I"$(SOES_DIR)",) -c "$$source" -o "$$object" || exit 1; \
	done && \
	$(AR) rcs "$$TMP_LIBRARY_DIR/libecat_upgrade.a" "$$TMP_LIBRARY_DIR/"*.o && \
	$(PYTHON) -c 'import shutil,sys; src=open(sys.argv[1], "rb"); dst=open(sys.argv[2], "xb"); shutil.copyfileobj(src,dst); dst.close(); src.close()' "$$TMP_LIBRARY_DIR/libecat_upgrade.a" "$(UPGRADE_BUILD_DIR)/libecat_upgrade.a" && \
	$(PYTHON) tools/safe_build.py record --build-dir "$(UPGRADE_BUILD_DIR)" --files libecat_upgrade.a

test-upgrade-build:
	@CC="$(CC)" AR="$(AR)" $(PYTHON) tests/test_upgrade_build.py

vectors:
	@if [ "$(OVERWRITE)" = "1" ]; then \
		$(PYTHON) tests/generate_vectors.py --overwrite; \
	else \
		$(PYTHON) tests/generate_vectors.py; \
	fi

check-quotes:
	@echo ">>> 执行 SOES 源码引文三方核验 (来源目录: $(SOES_DIR)) <<<"
	@if [ ! -d "$(SOES_DIR)" ]; then \
		echo "[FATAL] SOES 源码目录不存在: $(SOES_DIR)"; \
		echo "可通过传递参数指定: make check-quotes SOES_DIR=/path/to/soes"; \
		exit 1; \
	fi
	@$(PYTHON) tools/verify_soes_quotes.py --soes-dir $(SOES_DIR)

check-pdf-quotes:
	@echo ">>> 执行厂商 PDF 引文与跨页章节归属严格核验 <<<"
	@if [ ! -f "$(PDF_FILE)" ]; then \
		echo "[FATAL] 厂商 PDF 不存在: $(PDF_FILE)"; \
		exit 1; \
	fi
	@$(PYTHON) tools/gen_pdf_cite_table.py --check
	@$(PYTHON) tools/verify_pdf_quotes.py --pdf-path $(PDF_FILE)

gen-pdf-table:
	@$(PYTHON) tools/gen_pdf_cite_table.py --update

test: test-examples test-ssc-async test-target-async test-core-async test-upgrade-session test-target-registry test-transfer-bidirectional test-transport-endpoint test-transport-plugin test-ldr-framework test-ldr-trim-matrix test-end-to-end test-upgrade-build
	@which pdftotext >/dev/null 2>&1 || (echo "错误: pdftotext 缺失，请安装 poppler-utils (macOS: brew install poppler)" && exit 1)
	@TMP_BUILD_DIR=$$(mktemp -d /tmp/foe_build_test_XXXXXX) && \
	trap 'rm -rf "$$TMP_BUILD_DIR"' EXIT INT TERM && \
	echo "--- 在独立隔离构建目录运行核心测试套件 (构建目录: $$TMP_BUILD_DIR) ---" && \
	mkdir -p "$$TMP_BUILD_DIR/vectors" && \
	VECTORS_DIR="$$TMP_BUILD_DIR/vectors" $(PYTHON) tests/generate_vectors.py --out-dir "$$TMP_BUILD_DIR/vectors" && \
	$(CC) $(CFLAGS) -o "$$TMP_BUILD_DIR/test_runner_efw" $(SRC_EFW) $(TEST_EFW_SRC) && \
	$(CC) $(CFLAGS) -o "$$TMP_BUILD_DIR/test_runner_core" $(SRC_CORE) $(TEST_CORE_SRC) && \
	$(CC) $(CFLAGS) -o "$$TMP_BUILD_DIR/test_runner_ssc_mock" $(SRC_SSC_ADAPTER) $(TEST_SSC_SRC) && \
	VECTORS_DIR="$$TMP_BUILD_DIR/vectors" "$$TMP_BUILD_DIR/test_runner_efw" && \
	$(PYTHON) tests/test_efw_pack.py && \
	$(PYTHON) tests/test_fw_merge.py && \
	CC="$(CC)" $(PYTHON) tests/test_esi2sii.py && \
	$(PYTHON) tests/test_check_soes_hash.py && \
	$(PYTHON) tests/test_external_deps_guard.py && \
	$(PYTHON) tests/test_review_docs.py && \
	CC="$(CC)" $(PYTHON) tests/test_config_override.py && \
	CC="$(CC)" $(PYTHON) tests/test_target_registry_abi.py && \
	CC="$(CC)" $(PYTHON) tests/test_bootloader_assertions.py && \
	"$$TMP_BUILD_DIR/test_runner_core" && \
	echo "--- 运行 Beckhoff SSC 适配层抽象契约测试 (Mock 环境) ---" && \
	"$$TMP_BUILD_DIR/test_runner_ssc_mock" && \
	echo "--- 运行普通测试二进制受限栈回归核验 (8MB 与 1MB 栈) ---" && \
	(ulimit -s 8192 && "$$TMP_BUILD_DIR/test_runner_core" >/dev/null) && \
	(ulimit -s 1024 && "$$TMP_BUILD_DIR/test_runner_core" >/dev/null) && \
	echo "  [PASS] 普通 test_runner_core 在 8MB 与 1MB 栈下运行正常" && \
	(ulimit -s 8192 && "$$TMP_BUILD_DIR/test_runner_ssc_mock" >/dev/null) && \
	(ulimit -s 1024 && "$$TMP_BUILD_DIR/test_runner_ssc_mock" >/dev/null) && \
	echo "  [PASS] 普通 test_runner_ssc_mock 在 8MB 与 1MB 栈下运行正常" && \
	(ulimit -s 8192 && VECTORS_DIR="$$TMP_BUILD_DIR/vectors" "$$TMP_BUILD_DIR/test_runner_efw" >/dev/null) && \
	(ulimit -s 1024 && VECTORS_DIR="$$TMP_BUILD_DIR/vectors" "$$TMP_BUILD_DIR/test_runner_efw" >/dev/null) && \
	echo "  [PASS] 普通 test_runner_efw 在 8MB 与 1MB 栈下运行正常" && \
	$(PYTHON) tests/test_verify_quotes.py && \
	$(PYTHON) tests/test_verify_pdf_quotes.py

# Optional upstream dependency; CI downloads and verifies the pinned release.
test-monocypher:
	@if [ -z "$(MONOCYPHER_DIR)" ] || [ ! -f "$(MONOCYPHER_DIR)/monocypher.c" ] || [ ! -f "$(MONOCYPHER_DIR)/monocypher.h" ] || [ ! -f "$(MONOCYPHER_DIR)/optional/monocypher-ed25519.c" ] || [ ! -f "$(MONOCYPHER_DIR)/optional/monocypher-ed25519.h" ]; then \
		echo "错误: 请通过 MONOCYPHER_DIR 指定仓库外 Monocypher 4.0.3 的 src 目录"; exit 1; \
	fi
	@echo "--- 运行基于真实 Monocypher 4.0.3 的独立 Ed25519ph 真实加密运算与签名互操作验证 (目录: $(MONOCYPHER_DIR)) ---"
	@TMP_MONOCYPHER_DIR=$$(mktemp -d /tmp/ecat_monocypher_test_XXXXXX) && \
	trap 'rm -rf "$$TMP_MONOCYPHER_DIR"' EXIT INT TERM && \
	$(CC) $(CFLAGS) -Iexamples/crypto -I"$(MONOCYPHER_DIR)" -I"$(MONOCYPHER_DIR)/optional" \
		-o "$$TMP_MONOCYPHER_DIR/interop" src/ldr_crc32.c src/ecat_foe_efw.c src/ecat_foe_core.c \
		src/ecat_transfer.c src/ecat_target_registry.c src/ecat_upgrade_session.c \
		src/ecat_foe_core_async.c src/ecat_foe_target_async.c \
		examples/crypto/ecat_foe_monocypher_verifier.c tests/mock_driver.c tests/test_monocypher_interop.c \
		"$(MONOCYPHER_DIR)/monocypher.c" "$(MONOCYPHER_DIR)/optional/monocypher-ed25519.c" && \
	$(PYTHON) tests/test_monocypher_interop.py "$$TMP_MONOCYPHER_DIR/interop"

test-ssc-async:
	@TMP_ASYNC_DIR=$$(mktemp -d /tmp/foe_ssc_async_XXXXXX) && \
	trap 'rm -rf "$$TMP_ASYNC_DIR"' EXIT INT TERM && \
	$(CC) $(CFLAGS) -o "$$TMP_ASYNC_DIR/test_ssc_async_gate" \
		src/adapters/ecat_foe_ssc_async.c tests/test_ssc_async_gate.c && \
	"$$TMP_ASYNC_DIR/test_ssc_async_gate" && \
	$(CC) $(CFLAGS) -o "$$TMP_ASYNC_DIR/test_ssc_async_adapter" \
		$(SRC_SSC_ADAPTER) tests/mock_driver.c tests/test_ssc_async_adapter.c && \
	"$$TMP_ASYNC_DIR/test_ssc_async_adapter"

test-target-async:
	@TMP_ASYNC_DIR=$$(mktemp -d /tmp/foe_target_async_XXXXXX) && \
	trap 'rm -rf "$$TMP_ASYNC_DIR"' EXIT INT TERM && \
	$(CC) $(CFLAGS) -o "$$TMP_ASYNC_DIR/test_target_async" \
		src/ecat_foe_target_async.c tests/test_target_async.c && \
	"$$TMP_ASYNC_DIR/test_target_async"

test-core-async:
	@$(CC) $(CFLAGS) -fsyntax-only tests/test_upgrade_async_header.c
	@TMP_ASYNC_DIR=$$(mktemp -d /tmp/foe_core_async_XXXXXX) && \
	trap 'rm -rf "$$TMP_ASYNC_DIR"' EXIT INT TERM && \
	$(CC) $(CFLAGS) -o "$$TMP_ASYNC_DIR/test_core_async" \
		src/ldr_crc32.c src/ecat_foe_efw.c src/ecat_foe_core.c src/ecat_foe_target_async.c \
		src/ecat_foe_core_async.c src/adapters/ecat_foe_ssc_async.c \
		src/adapters/ecat_foe_ssc.c src/adapters/ecat_foe_transport.c src/adapters/ecat_transfer_file.c src/ecat_upgrade_session.c src/ecat_target_registry.c src/ecat_transfer.c tests/mock_driver.c tests/test_core_async.c && \
	"$$TMP_ASYNC_DIR/test_core_async"

test-sentinels:
	@$(PYTHON) tests/test_repo_sentinels.py

.PHONY: test-upgrade-session test-target-registry test-transfer-bidirectional test-transport-endpoint test-transport-plugin test-ldr-framework test-ldr-trim-matrix test-end-to-end
test-upgrade-session:
	@TMP_SESSION_DIR=$$(mktemp -d /tmp/ecat_upgrade_session_XXXXXX) && \
	trap 'rm -rf "$$TMP_SESSION_DIR"' EXIT INT TERM && \
	$(CC) $(CFLAGS) -o "$$TMP_SESSION_DIR/test_upgrade_session" src/ecat_upgrade_session.c tests/test_upgrade_session.c && \
	"$$TMP_SESSION_DIR/test_upgrade_session"

test-target-registry:
	@TMP_REG_DIR=$$(mktemp -d /tmp/ecat_target_registry_XXXXXX) && \
	trap 'rm -rf "$$TMP_REG_DIR"' EXIT INT TERM && \
	$(CC) $(CFLAGS) -o "$$TMP_REG_DIR/test_target_registry" src/ecat_target_registry.c tests/test_target_registry.c && \
	"$$TMP_REG_DIR/test_target_registry"

test-transfer-bidirectional:
	@TMP_XFER_DIR=$$(mktemp -d /tmp/ecat_transfer_XXXXXX) && \
	trap 'rm -rf "$$TMP_XFER_DIR"' EXIT INT TERM && \
	$(CC) $(CFLAGS) -o "$$TMP_XFER_DIR/test_transfer_bidirectional" src/ldr_crc32.c src/ecat_foe_core.c src/ecat_foe_target_async.c src/ecat_foe_core_async.c src/adapters/ecat_foe_transport.c src/adapters/ecat_transfer_file.c src/ecat_transfer.c src/ecat_target_registry.c src/ecat_upgrade_session.c src/ecat_foe_efw.c tests/test_transfer_bidirectional.c && \
	"$$TMP_XFER_DIR/test_transfer_bidirectional"

test-transport-endpoint:
	@TMP_EP_DIR=$$(mktemp -d /tmp/ecat_ep_XXXXXX) && \
	trap 'rm -rf "$$TMP_EP_DIR"' EXIT INT TERM && \
	$(CC) $(CFLAGS) -o "$$TMP_EP_DIR/test_transport_endpoint" src/ldr_crc32.c src/ecat_foe_core.c src/ecat_foe_target_async.c src/ecat_foe_core_async.c src/ecat_transfer.c src/ecat_transport_endpoint.c src/ecat_target_registry.c src/ecat_upgrade_session.c src/ecat_foe_efw.c tests/test_transport_endpoint.c && \
	"$$TMP_EP_DIR/test_transport_endpoint"

test-transport-plugin:
	@TMP_PLG_DIR=$$(mktemp -d /tmp/ecat_plg_XXXXXX) && \
	trap 'rm -rf "$$TMP_PLG_DIR"' EXIT INT TERM && \
	$(CC) $(CFLAGS) -o "$$TMP_PLG_DIR/test_transport_plugin" src/ldr_crc32.c src/ecat_foe_core.c src/ecat_foe_target_async.c src/ecat_foe_core_async.c src/ecat_transfer.c src/ecat_transport_endpoint.c src/ecat_transport_plugin.c src/ecat_target_registry.c src/ecat_upgrade_session.c src/ecat_foe_efw.c src/adapters/ecat_foe_transport.c src/adapters/ecat_transfer_file.c tests/test_transport_plugin.c && \
	"$$TMP_PLG_DIR/test_transport_plugin"

test-ldr-framework:
	@TMP_LDR_DIR=$$(mktemp -d /tmp/ldr_fw_XXXXXX) && \
	trap 'rm -rf "$$TMP_LDR_DIR"' EXIT INT TERM && \
	$(CC) $(CFLAGS) -o "$$TMP_LDR_DIR/test_ldr_framework" src/ldr_crc32.c src/ecat_transfer.c src/ecat_transport_endpoint.c src/ecat_transport_plugin.c src/ecat_target_registry.c src/ecat_upgrade_session.c src/ecat_foe_efw.c src/ldr_format_plugin.c src/plugins/ldr_format_efw.c src/plugins/ldr_format_raw.c src/ldr_fw_pipeline.c src/ldr_loader.c tests/test_ldr_framework.c && \
	"$$TMP_LDR_DIR/test_ldr_framework"

test-ldr-trim-matrix:
	@TMP_MTX_DIR=$$(mktemp -d /tmp/ldr_mtx_XXXXXX) && \
	trap 'rm -rf "$$TMP_MTX_DIR"' EXIT INT TERM && \
	echo "--- 验证构建裁剪矩阵 (4 种独立静态库配置 + 链接级零 FoE 依赖核验) ---" && \
	NEUTRAL_SRCS="src/ldr_crc32.c src/ecat_upgrade_session.c src/ecat_target_registry.c src/ecat_transfer.c src/ecat_transport_endpoint.c src/ecat_transport_plugin.c src/ldr_format_plugin.c src/ldr_fw_pipeline.c src/ldr_loader.c" && \
	FOE_CORE_SRCS="src/ecat_foe_efw.c src/ecat_foe_core.c src/ecat_foe_target_async.c src/ecat_foe_core_async.c" && \
	mkdir -p "$$TMP_MTX_DIR/m1" "$$TMP_MTX_DIR/m2" "$$TMP_MTX_DIR/m3" "$$TMP_MTX_DIR/m4" && \
	for s in $$NEUTRAL_SRCS; do $(CC) $(filter-out -Itests/stubs,$(CFLAGS)) -c "$$s" -o "$$TMP_MTX_DIR/m1/$$(basename "$$s" .c).o" || exit 1; done && \
	$(AR) rcs "$$TMP_MTX_DIR/lib_neutral_only.a" "$$TMP_MTX_DIR/m1/"*.o && \
	if nm -u "$$TMP_MTX_DIR/lib_neutral_only.a" | grep -E 'ecat_foe_core|port_get_version_floor|ecat_foe_config_abi'; then echo "[FAIL] lib_neutral_only.a 存在残留 FoE 符号依赖"; exit 1; fi && \
	$(CC) $(filter-out -Itests/stubs,$(CFLAGS)) -Iexamples/custom_transport_template -o "$$TMP_MTX_DIR/test_uart_template" examples/custom_transport_template/ldr_uart_transport_template.c examples/custom_transport_template/test_uart_transport_template.c "$$TMP_MTX_DIR/lib_neutral_only.a" && \
	"$$TMP_MTX_DIR/test_uart_template" && \
	$(CC) $(filter-out -Itests/stubs,$(CFLAGS)) -c src/plugins/ldr_format_raw.c -o "$$TMP_MTX_DIR/m1/ldr_format_raw.o" && \
	$(CC) $(filter-out -Itests/stubs,$(CFLAGS)) -Iexamples/custom_transport_template -o "$$TMP_MTX_DIR/test_uart_async_fw_example" examples/custom_transport_template/ldr_uart_transport_template.c examples/custom_transport_template/test_uart_async_fw_example.c "$$TMP_MTX_DIR/m1/ldr_format_raw.o" "$$TMP_MTX_DIR/lib_neutral_only.a" && \
	"$$TMP_MTX_DIR/test_uart_async_fw_example" && \
	$(CC) $(filter-out -Itests/stubs,$(CFLAGS)) -c src/ecat_foe_efw.c -o "$$TMP_MTX_DIR/m2/ecat_foe_efw.o" && \
	$(CC) $(filter-out -Itests/stubs,$(CFLAGS)) -c src/plugins/ldr_format_efw.c -o "$$TMP_MTX_DIR/m2/ldr_format_efw.o" && \
	$(AR) rcs "$$TMP_MTX_DIR/lib_with_efw.a" "$$TMP_MTX_DIR/m1/"*.o "$$TMP_MTX_DIR/m2/"*.o && \
	$(CC) $(filter-out -Itests/stubs,$(CFLAGS)) -DLDR_NEUTRAL_BUILD=1 -c src/adapters/ecat_transfer_file.c -o "$$TMP_MTX_DIR/m3/ecat_transfer_file.o" && \
	$(AR) rcs "$$TMP_MTX_DIR/lib_with_file.a" "$$TMP_MTX_DIR/m1/"*.o "$$TMP_MTX_DIR/m3/ecat_transfer_file.o" && \
	for s in $$FOE_CORE_SRCS; do $(CC) $(filter-out -Itests/stubs,$(CFLAGS)) -c "$$s" -o "$$TMP_MTX_DIR/m4/$$(basename "$$s" .c).o" || exit 1; done && \
	$(CC) $(filter-out -Itests/stubs,$(CFLAGS)) -c src/adapters/ecat_foe_transport.c -o "$$TMP_MTX_DIR/m4/ecat_foe_transport.o" && \
	$(CC) $(filter-out -Itests/stubs,$(CFLAGS)) -c src/adapters/ecat_foe_ssc.c -o "$$TMP_MTX_DIR/m4/ecat_foe_ssc.o" && \
	$(CC) $(filter-out -Itests/stubs,$(CFLAGS)) -c src/adapters/ecat_foe_ssc_async.c -o "$$TMP_MTX_DIR/m4/ecat_foe_ssc_async.o" && \
	$(AR) rcs "$$TMP_MTX_DIR/lib_full_ssc_file.a" "$$TMP_MTX_DIR/m1/"*.o "$$TMP_MTX_DIR/m2/ldr_format_efw.o" "$$TMP_MTX_DIR/m3/ecat_transfer_file.o" "$$TMP_MTX_DIR/m4/"*.o && \
	echo "  [PASS] 4 种构建裁剪矩阵 + 链接级零 FoE 符号核验 + 自定义 UART 双向模板全部通过"

test-end-to-end:
	@TMP_E2E_DIR=$$(mktemp -d /tmp/ecat_e2e_XXXXXX) && \
	trap 'rm -rf "$$TMP_E2E_DIR"' EXIT INT TERM && \
	$(CC) $(CFLAGS) -o "$$TMP_E2E_DIR/test_end_to_end" src/ldr_crc32.c src/ecat_foe_core.c src/ecat_foe_target_async.c src/ecat_foe_core_async.c src/ecat_transfer.c src/ecat_transport_endpoint.c src/ecat_target_registry.c src/ecat_upgrade_session.c src/ecat_foe_efw.c src/adapters/ecat_foe_transport.c src/adapters/ecat_foe_soes.c src/adapters/ecat_foe_ssc.c src/adapters/ecat_foe_ssc_async.c src/adapters/ecat_transfer_file.c tests/test_end_to_end_multitransport.c && \
	"$$TMP_E2E_DIR/test_end_to_end"

test-examples:
	@TMP_BUILD_DIR=$$(mktemp -d /tmp/foe_build_examples_XXXXXX) && \
	trap 'rm -rf "$$TMP_BUILD_DIR"' EXIT INT TERM && \
	echo "--- 编译并运行宿主参考示例 (构建目录: $$TMP_BUILD_DIR) ---" && \
	$(CC) $(CFLAGS) -o "$$TMP_BUILD_DIR/host_demo" $(EXAMPLES_HOST_DEMO_SRC) && \
	$(PYTHON) -c 'open("'$$TMP_BUILD_DIR'/raw_payload.bin", "wb").write(bytes([0x55] * 64))' && \
	$(PYTHON) tools/efw_pack.py pack \
		--bin "$$TMP_BUILD_DIR/raw_payload.bin" \
		--project-id 0x10010001 \
		--project-name SERVO_DRV \
		--hardware-id 0x00000001 \
		--hw-ver-min 1 \
		--hw-ver-max 1 \
		--target MCU \
		--fw-version 1.0.0.0 \
		--foe-packet-size 64 \
		--out "$$TMP_BUILD_DIR/packed_padded.efw" >/dev/null && \
	"$$TMP_BUILD_DIR/host_demo" "$$TMP_BUILD_DIR/packed_padded.efw" > "$$TMP_BUILD_DIR/run_output.tmp" && \
	diff -u examples/host_demo/expected_output.txt "$$TMP_BUILD_DIR/run_output.tmp" && \
	echo "  [PASS] host_demo 输出与 expected_output.txt 逐行比对完全匹配" && \
	(ulimit -s 8192 && "$$TMP_BUILD_DIR/host_demo" "$$TMP_BUILD_DIR/packed_padded.efw" >/dev/null) && \
	(ulimit -s 1024 && "$$TMP_BUILD_DIR/host_demo" "$$TMP_BUILD_DIR/packed_padded.efw" >/dev/null) && \
	echo "  [PASS] host_demo 在 8MB 与 1MB 栈下运行正常" && \
	echo "--- 运行 host_demo 外部隔离、同名哨兵保护与多实例并发验证 ---" && \
	$(PYTHON) tests/test_host_demo_isolation.py "$$TMP_BUILD_DIR/host_demo" "$$TMP_BUILD_DIR/packed_padded.efw" && \
	echo "--- 静态编译检查驱动模板与 Bootloader 接入参考 (在独立临时构建目录) ---" && \
	$(CC) $(CFLAGS) -c -o "$$TMP_BUILD_DIR/driver_template.o" $(EXAMPLES_DRIVER_TEMPLATE_SRC) && \
	$(CC) $(CFLAGS) -Iexamples/driver_template -o "$$TMP_BUILD_DIR/test_driver_template" tests/test_driver_template.c $(EXAMPLES_DRIVER_TEMPLATE_SRC) && \
	"$$TMP_BUILD_DIR/test_driver_template" && \
	$(CC) $(CFLAGS) -Iexamples/bootloader_soes -c -o "$$TMP_BUILD_DIR/bootloader_flash_driver.o" examples/bootloader_soes/bootloader_flash_driver.c && \
	$(CC) $(CFLAGS) -Iexamples/bootloader_soes -c -o "$$TMP_BUILD_DIR/bootloader_app.o" examples/bootloader_soes/bootloader_app.c && \
	$(CC) $(CFLAGS) -Iexamples/bootloader_soes -c -o "$$TMP_BUILD_DIR/bootloader_master_flow.o" examples/bootloader_soes/bootloader_master_flow.c && \
	echo "  [PASS] 驱动模板与 Bootloader 接入参考静态编译检查通过 (-Wall -Wextra -Werror -pedantic)"

test-bootloader:
	@if [ -z "$(SOES_DIR)" ] || [ ! -f "$(SOES_DIR)/esc_foe.c" ] || [ ! -f "$(SOES_DIR)/esc.c" ]; then \
		echo "错误: SOES_DIR 缺失或未包含 esc_foe.c / esc.c: '$(SOES_DIR)'"; \
		echo "使用方法: make test-bootloader SOES_DIR=/path/to/soes"; \
		exit 1; \
	fi
	@$(PYTHON) tools/check_soes_hash.py --soes-dir "$(SOES_DIR)" $(if $(filter 1,$(SOES_HASH_STRICT)),--strict,)
	@TMP_SOES_DIR=$$(mktemp -d /tmp/foe_build_bootloader_XXXXXX) && \
	trap 'rm -rf "$$TMP_SOES_DIR"' EXIT INT TERM && \
	echo "--- 在独立隔离构建目录编译并运行最小 Bootloader 集成验证 (构建目录: $$TMP_SOES_DIR) ---" && \
	$(CC) $(SOES_CFLAGS) -Iexamples/bootloader_soes -o "$$TMP_SOES_DIR/test_runner_bootloader_soes" $(SRC_CORE) $(EXAMPLES_BOOTLOADER_ALL_SRC) $(SOES_DIR)/esc_foe.c $(SOES_DIR)/esc.c && \
	"$$TMP_SOES_DIR/test_runner_bootloader_soes" && \
	(ulimit -s 8192 && "$$TMP_SOES_DIR/test_runner_bootloader_soes" >/dev/null) && \
	(ulimit -s 1024 && "$$TMP_SOES_DIR/test_runner_bootloader_soes" >/dev/null) && \
	echo "  [PASS] 最小 Bootloader 集成测试在 8MB 与 1MB 栈下运行正常"

test-soes:
	@if [ -z "$(SOES_DIR)" ] || [ ! -f "$(SOES_DIR)/esc_foe.c" ] || [ ! -f "$(SOES_DIR)/esc.c" ]; then \
		echo "错误: SOES_DIR 缺失或未包含 esc_foe.c / esc.c: '$(SOES_DIR)'"; \
		echo "使用方法: make test-soes SOES_DIR=/path/to/soes"; \
		exit 1; \
	fi
	@$(PYTHON) tools/check_soes_hash.py --soes-dir "$(SOES_DIR)" $(if $(filter 1,$(SOES_HASH_STRICT)),--strict,)
	@TMP_SOES_DIR=$$(mktemp -d /tmp/foe_build_soes_XXXXXX) && \
	trap 'rm -rf "$$TMP_SOES_DIR"' EXIT INT TERM && \
	echo "--- 在独立隔离构建目录编译并运行真实 SOES Harness (构建目录: $$TMP_SOES_DIR) ---" && \
	$(CC) $(SOES_CFLAGS) -o "$$TMP_SOES_DIR/test_runner_soes_real" $(SRC_CORE) $(TEST_SOES_HARNESS_SRC) tests/mock_driver.c $(SOES_DIR)/esc_foe.c $(SOES_DIR)/esc.c && \
	"$$TMP_SOES_DIR/test_runner_soes_real" && \
	(ulimit -s 8192 && "$$TMP_SOES_DIR/test_runner_soes_real" >/dev/null) && \
	(ulimit -s 1024 && "$$TMP_SOES_DIR/test_runner_soes_real" >/dev/null) && \
	echo "  [PASS] 真实 SOES Harness 在 8MB 与 1MB 栈下运行正常" && \
	echo "--- 在独立隔离构建目录编译并运行最小 Bootloader 集成验证 (构建目录: $$TMP_SOES_DIR) ---" && \
	$(CC) $(SOES_CFLAGS) -Iexamples/bootloader_soes -o "$$TMP_SOES_DIR/test_runner_bootloader_soes" $(SRC_CORE) $(EXAMPLES_BOOTLOADER_ALL_SRC) $(SOES_DIR)/esc_foe.c $(SOES_DIR)/esc.c && \
	"$$TMP_SOES_DIR/test_runner_bootloader_soes" && \
	(ulimit -s 8192 && "$$TMP_SOES_DIR/test_runner_bootloader_soes" >/dev/null) && \
	(ulimit -s 1024 && "$$TMP_SOES_DIR/test_runner_bootloader_soes" >/dev/null) && \
	echo "  [PASS] 最小 Bootloader 集成测试在 8MB 与 1MB 栈下运行正常"

# ASan 内存与未定义行为核验目标 (完整运行示例、Python 工具与全套 C 二进制测试)
# 历史构建与环境条件复核说明:
# 1. 历史复核事实 (commit 9c78bc2 与 c1792c4):
#    - 在 macOS 下通过 GNU Make 执行 `make test-asan` 时，Make 为子进程赋予了较大栈上限 (实测为 65520KB)，测试退出码为 0；
#    - 但生成的同一 ASan 二进制脱离 make 时，在 commit c1792c4 实测：以 ulimit -s 8192 (8MB) 或 1024 (1MB) 独立执行，
#      均因多个测试用例将 1MB 模拟缓冲区分配于栈上且被 Clang -O2 内联至 main()，导致 stack-overflow 退出码 134，堆栈指向 main 入口。
# 2. 夹具修复与回归验证 (commit e31190d 起):
#    已将 tests/test_core.c 内测试夹具统一调整为静态存储 (static/BSS)。
#    回归核验：同一 ASan 二进制在 ulimit -s 8192 与 1024 下独立执行均顺利通过 (退出码 0)。
# 3. 栈帧尺寸限定：核心库代码 (src/ecat_foe_core.c) 为零动态分配，内部函数最大栈帧约 240 字节系在当前所测宿主环境
#    (macOS arm64 / Apple Clang) 下的静态测量值，而非通用常量。
test-asan:
	@$(MAKE) test-upgrade-session CC="$(CC)" CFLAGS="$(CFLAGS) -fsanitize=address,undefined -g"
	@$(MAKE) test-target-registry CC="$(CC)" CFLAGS="$(CFLAGS) -fsanitize=address,undefined -g"
	@$(MAKE) test-transfer-bidirectional CC="$(CC)" CFLAGS="$(CFLAGS) -fsanitize=address,undefined -g"
	@$(MAKE) test-transport-endpoint CC="$(CC)" CFLAGS="$(CFLAGS) -fsanitize=address,undefined -g"
	@$(MAKE) test-transport-plugin CC="$(CC)" CFLAGS="$(CFLAGS) -fsanitize=address,undefined -g"
	@$(MAKE) test-ldr-framework CC="$(CC)" CFLAGS="$(CFLAGS) -fsanitize=address,undefined -g"
	@$(MAKE) test-ldr-trim-matrix CC="$(CC)" CFLAGS="$(CFLAGS) -fsanitize=address,undefined -g"
	@$(MAKE) test-end-to-end CC="$(CC)" CFLAGS="$(CFLAGS) -fsanitize=address,undefined -g"
	@which pdftotext >/dev/null 2>&1 || (echo "错误: pdftotext 缺失，请安装 poppler-utils (macOS: brew install poppler)" && exit 1)
	@echo "--- 编译并运行宿主示例套件 (ASan/UBSan 模式) ---"
	@$(MAKE) test-examples CC="$(CC)" CFLAGS="$(CFLAGS) -fsanitize=address,undefined -g"
	@TMP_ASAN_DIR=$$(mktemp -d /tmp/foe_build_asan_XXXXXX) && \
	trap 'rm -rf "$$TMP_ASAN_DIR"' EXIT INT TERM && \
	echo "--- 在独立隔离构建目录运行 ASan/UBSan 核心测试套件 (构建目录: $$TMP_ASAN_DIR) ---" && \
	mkdir -p "$$TMP_ASAN_DIR/vectors" && \
	VECTORS_DIR="$$TMP_ASAN_DIR/vectors" $(PYTHON) tests/generate_vectors.py --out-dir "$$TMP_ASAN_DIR/vectors" && \
	$(CC) $(CFLAGS) -fsanitize=address,undefined -g -o "$$TMP_ASAN_DIR/test_runner_efw" $(SRC_EFW) $(TEST_EFW_SRC) && \
	$(CC) $(CFLAGS) -fsanitize=address,undefined -g -o "$$TMP_ASAN_DIR/test_runner_core" $(SRC_CORE) $(TEST_CORE_SRC) && \
	$(CC) $(CFLAGS) -fsanitize=address,undefined -g -o "$$TMP_ASAN_DIR/test_runner_ssc_mock" $(SRC_SSC_ADAPTER) $(TEST_SSC_SRC) && \
	$(CC) $(CFLAGS) -fsanitize=address,undefined -g -o "$$TMP_ASAN_DIR/test_ssc_async_gate" src/adapters/ecat_foe_ssc_async.c tests/test_ssc_async_gate.c && \
	$(CC) $(CFLAGS) -fsanitize=address,undefined -g -o "$$TMP_ASAN_DIR/test_ssc_async_adapter" $(SRC_SSC_ADAPTER) tests/mock_driver.c tests/test_ssc_async_adapter.c && \
	$(CC) $(CFLAGS) -fsanitize=address,undefined -g -o "$$TMP_ASAN_DIR/test_target_async" src/ecat_foe_target_async.c tests/test_target_async.c && \
	$(CC) $(CFLAGS) -fsanitize=address,undefined -g -o "$$TMP_ASAN_DIR/test_core_async" src/ldr_crc32.c src/ecat_foe_efw.c src/ecat_foe_core.c src/ecat_foe_target_async.c src/ecat_foe_core_async.c src/adapters/ecat_foe_ssc_async.c src/adapters/ecat_foe_ssc.c src/adapters/ecat_foe_transport.c src/adapters/ecat_transfer_file.c src/ecat_upgrade_session.c src/ecat_target_registry.c src/ecat_transfer.c tests/mock_driver.c tests/test_core_async.c && \
	VECTORS_DIR="$$TMP_ASAN_DIR/vectors" "$$TMP_ASAN_DIR/test_runner_efw" && \
	$(PYTHON) tests/test_efw_pack.py && \
	"$$TMP_ASAN_DIR/test_runner_core" && \
	echo "--- 运行 Beckhoff SSC 适配层抽象契约测试 (ASan/UBSan Mock 环境) ---" && \
	"$$TMP_ASAN_DIR/test_runner_ssc_mock" && \
	"$$TMP_ASAN_DIR/test_ssc_async_gate" && \
	"$$TMP_ASAN_DIR/test_ssc_async_adapter" && \
	"$$TMP_ASAN_DIR/test_target_async" && \
	"$$TMP_ASAN_DIR/test_core_async" && \
	echo "--- 运行 ASan 受限栈回归核验 (8MB 与 1MB 栈) ---" && \
	(ulimit -s 8192 && "$$TMP_ASAN_DIR/test_runner_core" >/dev/null) && \
	echo "  [PASS] ASan 二进制在 ulimit -s 8192 (8MB 栈) 下直接运行正常退出 (rc=0)" && \
	(ulimit -s 1024 && "$$TMP_ASAN_DIR/test_runner_core" >/dev/null) && \
	echo "  [PASS] ASan 二进制在 ulimit -s 1024 (1MB 栈) 下直接运行正常退出 (rc=0)" && \
	(ulimit -s 8192 && "$$TMP_ASAN_DIR/test_runner_ssc_mock" >/dev/null) && \
	echo "  [PASS] ASan test_runner_ssc_mock 在 8MB 栈下运行正常" && \
	(ulimit -s 1024 && "$$TMP_ASAN_DIR/test_runner_ssc_mock" >/dev/null) && \
	echo "  [PASS] ASan test_runner_ssc_mock 在 1MB 栈下运行正常" && \
	(ulimit -s 8192 && VECTORS_DIR="$$TMP_ASAN_DIR/vectors" "$$TMP_ASAN_DIR/test_runner_efw" >/dev/null) && \
	(ulimit -s 1024 && VECTORS_DIR="$$TMP_ASAN_DIR/vectors" "$$TMP_ASAN_DIR/test_runner_efw" >/dev/null) && \
	echo "  [PASS] ASan test_runner_efw 在 8MB 与 1MB 栈下运行正常" && \
	$(PYTHON) tests/test_verify_quotes.py && \
	$(PYTHON) tests/test_verify_pdf_quotes.py

clean:
	@echo "--- 执行安全清理 (安全模式: 仅清理明确由构建生成的隔离产物，不匹配或删除用户文件) ---"
	@if [ -d "$(BUILD_DIR)" ]; then \
		$(PYTHON) tools/safe_build.py clean --build-dir "$(BUILD_DIR)"; \
	fi
