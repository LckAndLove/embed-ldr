#!/usr/bin/env python3
"""
tests/test_efw_pack.py: Python efw_pack.py 打包与交叉验证测试
"""

import os
import sys
import tempfile
import subprocess
import binascii
import signal

ROOT_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PACK_TOOL = os.path.join(ROOT_DIR, 'tools', 'efw_pack.py')


def test_overwrite_write_failure_preserves_output():
    """A failed pack or extract must not truncate an existing output."""
    if os.name != 'posix' or not hasattr(signal, 'SIGXFSZ'):
        return
    import resource
    with tempfile.TemporaryDirectory() as tmpdir:
        source = os.path.join(tmpdir, 'input.bin')
        package = os.path.join(tmpdir, 'source.efw')
        output = os.path.join(tmpdir, 'output.bin')
        with open(source, 'wb') as f:
            f.write(b'A' * 4096)
        pack = [sys.executable, PACK_TOOL, 'pack', '-i', source, '-p', '1', '-d', '1',
                '-t', 'MCU', '-v', '1.0.0.0', '-o']
        assert subprocess.run(pack + [package], capture_output=True).returncode == 0

        def limit_output():
            signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
            resource.setrlimit(resource.RLIMIT_FSIZE, (1024, 1024))

        for args in (pack + [output, '--overwrite'],
                     [sys.executable, PACK_TOOL, 'unpack', package,
                      '--extract-bin', output, '--overwrite']):
            with open(output, 'wb') as f:
                f.write(b'original output')
            result = subprocess.run(args, capture_output=True, preexec_fn=limit_output)
            assert result.returncode != 0
            with open(output, 'rb') as f:
                assert f.read() == b'original output'
            assert not any(name.startswith('.ecat-efw-') for name in os.listdir(tmpdir))
        # New output paths must also be removed after a failed write or close.
        for args in (pack + [output],
                     [sys.executable, PACK_TOOL, 'unpack', package,
                      '--extract-bin', output]):
            os.unlink(output)
            result = subprocess.run(args, capture_output=True, preexec_fn=limit_output)
            assert result.returncode != 0
            assert not os.path.lexists(output)
            assert subprocess.run(args, capture_output=True).returncode == 0
        assert subprocess.run(pack + [output, '--overwrite'], capture_output=True).returncode == 0
        assert subprocess.run([sys.executable, PACK_TOOL, 'unpack', package,
                               '--extract-bin', output, '--overwrite'], capture_output=True).returncode == 0
        with open(output, 'rb') as f:
            assert f.read() == b'A' * 4096
    print('  [PASS] pack/unpack 写入失败保留原输出，成功后原子替换')


def test_overwrite_symlink_rejection():
    """Pack and unpack report symlinks without changing their targets."""
    if not hasattr(os, 'O_NOFOLLOW') or not hasattr(os, 'symlink'):
        return
    with tempfile.TemporaryDirectory() as tmpdir:
        source = os.path.join(tmpdir, 'input.bin')
        package = os.path.join(tmpdir, 'source.efw')
        target = os.path.join(tmpdir, 'target.bin')
        link = os.path.join(tmpdir, 'output')
        with open(source, 'wb') as f:
            f.write(b'payload')
        with open(target, 'wb') as f:
            f.write(b'preserve target')
        pack = [sys.executable, PACK_TOOL, 'pack', '-i', source, '-p', '1', '-d', '1',
                '-t', 'MCU', '-v', '1.0.0.0', '-o']
        assert subprocess.run(pack + [package], capture_output=True).returncode == 0
        try:
            os.symlink(target, link)
        except (OSError, NotImplementedError):
            return  # Platform or account does not permit creating symlinks.
        for command in (pack + [link, '--overwrite'],
                        [sys.executable, PACK_TOOL, 'unpack', package,
                         '--extract-bin', link, '--overwrite']):
            result = subprocess.run(command, capture_output=True, text=True)
            assert result.returncode != 0 and 'symlink' in result.stderr.lower()
            assert os.path.islink(link)
            with open(target, 'rb') as f:
                assert f.read() == b'preserve target'
            assert not any(name.startswith('.ecat-efw-') for name in os.listdir(tmpdir))
    print('  [PASS] pack/unpack 明确拒绝覆盖符号链接并保留目标')


def test_positive_cross_check():
    """验证 Python 打包输出与 efw-format 8.1 规范转储逐字节一致"""
    with tempfile.TemporaryDirectory() as tmpdir:
        payload = bytes(range(16))
        bin_path = os.path.join(tmpdir, 'payload.bin')
        with open(bin_path, 'wb') as f:
            f.write(payload)

        out_path = os.path.join(tmpdir, 'out.efw')
        cmd = [
            sys.executable, PACK_TOOL, 'pack',
            '--bin', bin_path,
            '--project-id', '0x10010001',
            '--project-name', 'SERVO_DRV',
            '--hardware-id', '0x00000001',
            '--hw-ver-min', '1',
            '--hw-ver-max', '1',
            '--target', 'MCU',
            '--fw-version', '1.2.3.4',
            '--min-allow-version', '1.0.0.0',
            '--out', out_path
        ]
        res = subprocess.run(cmd, capture_output=True, text=True)
        assert res.returncode == 0, f"打包失败: {res.stderr}"

        with open(out_path, 'rb') as f:
            data = f.read()
        assert len(data) == 148 + len(payload)
        assert data[:4] == b'ECFW'
        assert int.from_bytes(data[4:6], 'little') == 2
        assert int.from_bytes(data[6:8], 'little') == 148
        assert data[60:64] == b'SIG2'
        assert data[64:68] == bytes((1, 0, 0, 0))
        assert data[68:80] == bytes(12)
        assert data[80:144] == bytes(64)
        assert int.from_bytes(data[144:148], 'little') == binascii.crc32(data[:144])
        assert data[148:] == payload, "有效负载数据不一致"

        # 运行 inspect 验证
        res_insp = subprocess.run([sys.executable, PACK_TOOL, 'inspect', out_path], capture_output=True, text=True)
        assert res_insp.returncode == 0, f"inspect 验证失败: {res_insp.stderr}"
        renamed_path = os.path.join(tmpdir, 'customer-file.bin')
        os.rename(out_path, renamed_path)
        res_info = subprocess.run(
            [sys.executable, PACK_TOOL, 'info', renamed_path], capture_output=True, text=True)
        assert res_info.returncode == 0, f"info 验证失败: {res_info.stderr}"
        assert 'V1.2.3.4' in res_info.stdout
        assert '0x10010001' in res_info.stdout
        assert 'Header CRC32' in res_info.stdout and 'Payload CRC32' in res_info.stdout
        assert 'Package Date:      not provided' in res_info.stdout
        assert 'File Path:' not in res_info.stdout, "info 应保持简洁，不应混入 inspect 详细报告"

        # Historical headers are rejected: only the current format is supported.
        legacy = bytearray(64 + len(payload))
        legacy[:40] = data[:40]
        legacy[4:6] = (1).to_bytes(2, 'little')
        legacy[6:8] = (64).to_bytes(2, 'little')
        legacy[64:] = payload
        legacy[60:64] = (binascii.crc32(legacy[:60]) & 0xffffffff).to_bytes(4, 'little')
        legacy_path = os.path.join(tmpdir, 'legacy-v1.efw')
        with open(legacy_path, 'wb') as f:
            f.write(legacy)
        legacy_info = subprocess.run([sys.executable, PACK_TOOL, 'info', legacy_path],
                                     capture_output=True, text=True)
        assert legacy_info.returncode != 0, "旧格式必须拒绝"

        corrupted_path = os.path.join(tmpdir, 'corrupt.anything')
        with open(renamed_path, 'rb') as f:
            corrupt_data = bytearray(f.read())
        corrupt_data[-1] ^= 1
        with open(corrupted_path, 'wb') as f:
            f.write(corrupt_data)
        res_bad_info = subprocess.run(
            [sys.executable, PACK_TOOL, 'info', corrupted_path], capture_output=True, text=True)
        assert res_bad_info.returncode != 0, "info 不应把 CRC 错误的固件包判为有效"
    print("  [PASS] Python 打包正例与规范 8.1 逐字节交叉比对")


def test_filename_generator():
    """验证规范 FoE 文件名生成"""
    with tempfile.TemporaryDirectory() as tmpdir:
        bin_path = os.path.join(tmpdir, 'test.bin')
        with open(bin_path, 'wb') as f:
            f.write(b'\x00' * 10)

        # 切换工作目录以便测试默认文件名生成
        orig_cwd = os.getcwd()
        os.chdir(tmpdir)
        try:
            cmd = [
                sys.executable, PACK_TOOL, 'pack',
                '--bin', bin_path,
                '--project-id', '0x10010001',
                '--project-name', 'SERVO_DRV',
                '--hardware-id', '0x00000001',
                '--target', 'MCU',
                '--fw-version', '1.2.3.4'
            ]
            res = subprocess.run(cmd, capture_output=True, text=True)
            assert res.returncode == 0
            expected_name = 'SERVO_DRV_MCU_V1.2.3.4.efw'
            assert os.path.exists(expected_name), f"期望生成文件名 {expected_name} 未找到"
        finally:
            os.chdir(orig_cwd)
    print("  [PASS] 规范文件名生成格式 SERVO_DRV_MCU_V1.2.3.4.efw")


def test_empty_payload_rejected_without_output():
    """拒绝空固件，且不创建输出文件。"""
    with tempfile.TemporaryDirectory() as tmpdir:
        bin_path = os.path.join(tmpdir, 'empty.bin')
        out_path = os.path.join(tmpdir, 'empty.efw')
        with open(bin_path, 'wb'):
            pass
        cmd = [
            sys.executable, PACK_TOOL, 'pack',
            '--bin', bin_path,
            '--project-id', '0x10010001',
            '--hardware-id', '0x00000001',
            '--target', 'MCU',
            '--fw-version', '1.0.0.0',
            '--out', out_path
        ]
        res = subprocess.run(cmd, capture_output=True, text=True)
        assert res.returncode != 0, "空载荷不应生成可分发的固件包"
        assert 'payload cannot be empty' in res.stderr.lower(), res.stderr
        assert not os.path.exists(out_path), "拒绝空固件时不应创建输出包"

        # Also reject a hand-crafted, CRC-correct empty container at inspect time;
        # otherwise users could bypass pack's validation and extract it as valid.
        empty_efw = os.path.join(tmpdir, 'crafted-empty.efw')
        header = bytearray(148)
        header[:4] = b'ECFW'
        header[4:8] = (2).to_bytes(2, 'little') + (148).to_bytes(2, 'little')
        header[8:16] = bytes.fromhex('0100011001000000')
        header[16:24] = bytes.fromhex('0100010001000000')
        header[24:32] = bytes.fromhex('0000000000000000')
        header[60:68] = b'SIG2' + bytes((1, 0, 0, 0))
        header[32:40] = bytes(8)  # payload length and CRC of the empty payload
        header[144:148] = binascii.crc32(header[:144]).to_bytes(4, 'little')
        with open(empty_efw, 'wb') as f:
            f.write(header)
        extracted = os.path.join(tmpdir, 'should-not-extract.bin')
        inspected = subprocess.run(
            [sys.executable, PACK_TOOL, 'inspect', empty_efw,
             '--extract-bin', extracted], capture_output=True, text=True)
        assert inspected.returncode != 0, "inspect 不应接受手工构造的空固件"
        assert 'payload cannot be empty' in inspected.stderr.lower(), inspected.stderr
        assert not os.path.exists(extracted), "拒绝空固件时不得创建提取文件"
    print("  [PASS] 空固件打包被拒绝且未创建输出文件")


def test_foe_packet_size_padding():
    """验证 --foe-packet-size N 尾部填充规避空包"""
    with tempfile.TemporaryDirectory() as tmpdir:
        # N = 512
        # header_length = 148；若 payload = 512 - 148 = 364 字节，总长恰为 512。
        bin_364 = os.path.join(tmpdir, 'p364.bin')
        with open(bin_364, 'wb') as f:
            f.write(b'\xAA' * 364)

        # 1. MCU 目标 (非 SII) -> 补 1 字节 0xFF，总长变为 513
        out_mcu = os.path.join(tmpdir, 'mcu.efw')
        cmd1 = [
            sys.executable, PACK_TOOL, 'pack',
            '--bin', bin_364,
            '--project-id', '0x10010001',
            '--hardware-id', '0x00000001',
            '--target', 'MCU',
            '--fw-version', '1.0.0.0',
            '--foe-packet-size', '512',
            '--out', out_mcu
        ]
        res1 = subprocess.run(cmd1, capture_output=True, text=True)
        assert res1.returncode == 0
        with open(out_mcu, 'rb') as f:
            data_mcu = f.read()
        assert len(data_mcu) == 148 + 365, f"MCU 填充后总长应为 513，实际 {len(data_mcu)}"
        assert data_mcu[-1] == 0xFF, "末尾填充字节应当为 0xFF"

        # 2. SII 目标 -> 必须补 2 的整数倍 (2 字节 0xFF)，总长变为 514
        out_sii = os.path.join(tmpdir, 'sii.efw')
        cmd2 = [
            sys.executable, PACK_TOOL, 'pack',
            '--bin', bin_364,
            '--project-id', '0x10010001',
            '--hardware-id', '0x00000001',
            '--target', 'SII',
            '--fw-version', '1.0.0.0',
            '--foe-packet-size', '512',
            '--out', out_sii
        ]
        res2 = subprocess.run(cmd2, capture_output=True, text=True)
        assert res2.returncode == 0
        with open(out_sii, 'rb') as f:
            data_sii = f.read()
        assert len(data_sii) == 148 + 366, f"SII 填充后总长应为 514，实际 {len(data_sii)}"
        assert data_sii[-2:] == b'\xFF\xFF', "SII 末尾必须补 2 字节 0xFF"
        for target, size in [('MCU', 1), ('SII', 2)]:
            output = os.path.join(tmpdir, f'invalid-{target}.efw')
            cmd = [sys.executable, PACK_TOOL, 'pack', '--bin', bin_364,
                   '--project-id', '0x10010001', '--hardware-id', '1',
                   '--target', target, '--fw-version', '1.0.0.0',
                   '--foe-packet-size', str(size), '--out', output]
            result = subprocess.run(cmd, capture_output=True, text=True)
            assert result.returncode != 0 and not os.path.exists(output)
            assert 'padding' in result.stderr.lower()
    print("  [PASS] --foe-packet-size 512 规避填充 (MCU 补 1B / SII 偶数补 2B)")


def test_signed_package_round_trip():
    """确定性 Ed25519ph 向量：生成、检查、错误密钥和篡改拒绝。"""
    try:
        from nacl import bindings
        required = ('crypto_sign_seed_keypair', 'crypto_sign_ed25519ph_state',
                    'crypto_sign_ed25519ph_update', 'crypto_sign_ed25519ph_final_create')
        if not all(hasattr(bindings, name) for name in required):
            raise ImportError
    except ImportError:
        print("  [SKIP] PyNaCl/librariesodium Ed25519ph 未安装；CI 打包任务会安装并运行此测试")
        return

    with tempfile.TemporaryDirectory() as tmpdir:
        seed = bytes(range(32))
        wrong_seed = bytes(range(1, 33))
        seed_path = os.path.join(tmpdir, 'private-seed.bin')
        wrong_seed_path = os.path.join(tmpdir, 'wrong-seed.bin')
        pub_path = os.path.join(tmpdir, 'trusted-public.bin')
        payload_path = os.path.join(tmpdir, 'payload.bin')
        signed_path = os.path.join(tmpdir, 'signed.efw')
        with open(seed_path, 'wb') as f:
            f.write(seed)
        with open(wrong_seed_path, 'wb') as f:
            f.write(wrong_seed)
        with open(payload_path, 'wb') as f:
            f.write(bytes((i * 13 + 7) & 0xff for i in range(257)))

        cmd = [sys.executable, PACK_TOOL, 'pack', '--bin', payload_path,
               '--project-id', '0x10010001', '--hardware-id', '1', '--target', 'MCU',
               '--fw-version', '2.3.4.5', '--min-allow-version', '1.0.0.0',
               '--signing-key', seed_path, '--public-key-out', pub_path, '--out', signed_path]
        packed = subprocess.run(cmd, capture_output=True, text=True)
        assert packed.returncode == 0, packed.stderr
        assert seed.hex() not in packed.stdout + packed.stderr
        assert os.path.getsize(pub_path) == 32
        fixture_path = os.path.join(ROOT_DIR, 'tests', 'fixtures',
                                    'efw-v2-ed25519ph-monocypher.efw')
        with open(fixture_path, 'rb') as f:
            reference_vector = f.read()
        with open(signed_path, 'rb') as f:
            cli_vector = f.read()
        assert cli_vector == reference_vector, \
            "PyNaCl CLI output must byte-match the Monocypher Ed25519ph reference vector"

        info = subprocess.run([sys.executable, PACK_TOOL, 'info', signed_path],
                              capture_output=True, text=True)
        assert info.returncode == 0 and 'Present (unverified)' in info.stdout
        verified = subprocess.run([sys.executable, PACK_TOOL, 'info', signed_path,
                                   '--public-key', pub_path], capture_output=True, text=True)
        assert verified.returncode == 0, verified.stderr
        assert 'Ed25519ph verified' in verified.stdout
        original_public_key = open(pub_path, 'rb').read()
        if hasattr(os, 'O_NOFOLLOW'):
            for output_path in (pub_path, os.path.join(tmpdir, 'public-hardlink')):
                if output_path != pub_path:
                    try:
                        os.link(pub_path, output_path)
                    except OSError:
                        continue
                attempted = subprocess.run(
                    [sys.executable, PACK_TOOL, 'unpack', signed_path,
                     '--public-key', pub_path, '--extract-bin', output_path, '--overwrite'],
                    capture_output=True, text=True)
                assert attempted.returncode != 0, '提取不得覆盖验签公钥或其硬链接'
                assert open(pub_path, 'rb').read() == original_public_key
                if output_path != pub_path:
                    os.unlink(output_path)

        # A public-key output failure must not create or overwrite the package.
        failed_package = os.path.join(tmpdir, 'failed-package.efw')
        missing_pub = os.path.join(tmpdir, 'missing-directory', 'public.bin')
        fail_cmd = cmd.copy()
        fail_cmd[fail_cmd.index(pub_path)] = missing_pub
        fail_cmd[fail_cmd.index(signed_path)] = failed_package
        failed = subprocess.run(fail_cmd, capture_output=True, text=True)
        assert failed.returncode != 0 and not os.path.exists(failed_package)
        existing_package = os.path.join(tmpdir, 'existing-package.efw')
        with open(existing_package, 'wb') as f:
            f.write(b'original package')
        if hasattr(os, 'O_NOFOLLOW'):
            overwrite_cmd = fail_cmd.copy()
            overwrite_cmd[overwrite_cmd.index(failed_package)] = existing_package
            overwrite_cmd.append('--overwrite')
            failed = subprocess.run(overwrite_cmd, capture_output=True, text=True)
            assert failed.returncode != 0
            assert open(existing_package, 'rb').read() == b'original package'
        os.mkdir(os.path.dirname(missing_pub))
        retried = subprocess.run(fail_cmd, capture_output=True, text=True)
        assert retried.returncode == 0, retried.stderr

        # If package creation fails, remove only the public key created by this call.
        orphan_pub = os.path.join(tmpdir, 'must-not-remain.pub')
        fail_cmd[fail_cmd.index(missing_pub)] = orphan_pub
        fail_cmd[fail_cmd.index(failed_package)] = signed_path
        failed = subprocess.run(fail_cmd, capture_output=True, text=True)
        assert failed.returncode != 0 and not os.path.exists(orphan_pub)
        wrong_pub, _ = bindings.crypto_sign_seed_keypair(wrong_seed)
        wrong_pub_path = os.path.join(tmpdir, 'wrong-public.bin')
        with open(wrong_pub_path, 'wb') as f:
            f.write(wrong_pub)
        wrong = subprocess.run([sys.executable, PACK_TOOL, 'inspect', signed_path,
                                '--public-key', wrong_pub_path], capture_output=True, text=True)
        assert wrong.returncode != 0 and ('Key ID' in wrong.stderr or 'Key ID' in wrong.stdout)

        original = bytearray(open(signed_path, 'rb').read())
        mutations = (('payload', 148, None), ('target', 20, 2), ('version', 24, None))
        for name, offset, explicit_value in mutations:
            altered = bytearray(original)
            altered[offset] = explicit_value if explicit_value is not None else altered[offset] ^ 1
            if name != 'payload':
                altered[144:148] = binascii.crc32(altered[:144]).to_bytes(4, 'little')
            bad_path = os.path.join(tmpdir, f'altered-{name}.efw')
            with open(bad_path, 'wb') as f:
                f.write(altered)
            result = subprocess.run([sys.executable, PACK_TOOL, 'info', bad_path,
                                     '--public-key', pub_path], capture_output=True, text=True)
            assert result.returncode != 0, f'{name} tampering must fail signature verification'

        truncated_path = os.path.join(tmpdir, 'truncated.efw')
        with open(truncated_path, 'wb') as f:
            f.write(original[:-1])
        truncated = subprocess.run([sys.executable, PACK_TOOL, 'info', truncated_path,
                                    '--public-key', pub_path], capture_output=True, text=True)
        assert truncated.returncode != 0
        malformed = bytearray(original)
        malformed[66:68] = (99).to_bytes(2, 'little')
        malformed[144:148] = binascii.crc32(malformed[:144]).to_bytes(4, 'little')
        malformed_path = os.path.join(tmpdir, 'malformed.efw')
        with open(malformed_path, 'wb') as f:
            f.write(malformed)
        bad_format = subprocess.run([sys.executable, PACK_TOOL, 'info', malformed_path],
                                    capture_output=True, text=True)
        assert bad_format.returncode != 0

        no_signing_key = subprocess.run(
            [sys.executable, PACK_TOOL, 'pack', '--bin', payload_path,
             '--project-id', '1', '--hardware-id', '1', '--target', 'MCU',
             '--fw-version', '1.0.0.0', '--public-key-out', os.path.join(tmpdir, 'orphan.pub')],
            capture_output=True, text=True)
        assert no_signing_key.returncode != 0
    print("  [PASS] Ed25519ph signed package vector, signature verification and tamper rejection")


def test_extended_targets_t0005_to_tffff():
    """验证 T0005..TFFFF 唯一双射目标编码、31B 命名边界、非 SII 补齐与歧义拒绝"""
    with tempfile.TemporaryDirectory() as tmpdir:
        bin_path = os.path.join(tmpdir, 'ext.bin')
        with open(bin_path, 'wb') as f:
            f.write(b'\x5A' * 364)

        orig_cwd = os.getcwd()
        os.chdir(tmpdir)
        try:
            # 1. 使用数值 42 与规范名 T002A 打包产出完全一致，且默认自动生成 SERVO_DRV_T002A_V1.2.3.4.efw (28 字节 <= 31)
            res_num = subprocess.run([
                sys.executable, PACK_TOOL, 'pack', '--bin', bin_path,
                '--project-id', '0x10010001', '--project-name', 'SERVO_DRV',
                '--hardware-id', '1', '--target', '42', '--fw-version', '1.2.3.4'
            ], capture_output=True, text=True)
            assert res_num.returncode == 0, res_num.stderr
            auto_name = os.path.join(tmpdir, 'SERVO_DRV_T002A_V1.2.3.4.efw')
            assert os.path.exists(auto_name)

            tok_out = os.path.join(tmpdir, 'tok.efw')
            res_tok = subprocess.run([
                sys.executable, PACK_TOOL, 'pack', '--bin', bin_path,
                '--project-id', '0x10010001', '--project-name', 'SERVO_DRV',
                '--hardware-id', '1', '--target', 'T002A', '--fw-version', '1.2.3.4',
                '--out', tok_out
            ], capture_output=True, text=True)
            assert res_tok.returncode == 0, res_tok.stderr
            assert open(auto_name, 'rb').read() == open(tok_out, 'rb').read()

            # 2. TFFFF (65535) 打包 + --foe-packet-size 512 仅补 1 字节 0xFF (非 SII)
            hi_out = os.path.join(tmpdir, 'hi.efw')
            res_hi = subprocess.run([
                sys.executable, PACK_TOOL, 'pack', '--bin', bin_path,
                '--project-id', '0x10010001', '--hardware-id', '1',
                '--target', 'TFFFF', '--fw-version', '1.0.0.0',
                '--foe-packet-size', '512', '--out', hi_out
            ], capture_output=True, text=True)
            assert res_hi.returncode == 0, res_hi.stderr
            hi_bytes = open(hi_out, 'rb').read()
            assert len(hi_bytes) == 148 + 365
            assert int.from_bytes(hi_bytes[20:22], 'little') == 0xFFFF

            # 3. inspect / info / unpack 输出规范名称 T002A 与 TFFFF
            info_42 = subprocess.run([sys.executable, PACK_TOOL, 'info', auto_name], capture_output=True, text=True)
            assert info_42.returncode == 0 and 'T002A (0x002A)' in info_42.stdout
            insp_hi = subprocess.run([sys.executable, PACK_TOOL, 'inspect', hi_out], capture_output=True, text=True)
            assert insp_hi.returncode == 0 and '65535 (TFFFF)' in insp_hi.stdout

            # 4. 超出 31 字节自动文件名预算必须拒绝
            too_long_proj = subprocess.run([
                sys.executable, PACK_TOOL, 'pack', '--bin', bin_path,
                '--project-id', '1', '--project-name', 'LONG_PROJECT_NAME',
                '--hardware-id', '1', '--target', 'T002A', '--fw-version', '1.2.3.4'
            ], capture_output=True, text=True)
            assert too_long_proj.returncode != 0 and '31 bytes' in too_long_proj.stderr

            # 5. 严禁非法或歧义目标编码: 0, 65536, T0000..T0004, 小写 T002a/t002A, 非 4 位 T2A, 旧别名 APP
            for bad_target in ('0', '0x0', '65536', '0x10000', 'T0000', 'T0001', 'T0004',
                               'T002a', 't002A', 'T2A', 'T0002A', 'APP', 'mcu'):
                bad_out = os.path.join(tmpdir, f'bad-{bad_target}.efw')
                bad_res = subprocess.run([
                    sys.executable, PACK_TOOL, 'pack', '--bin', bin_path,
                    '--project-id', '1', '--hardware-id', '1',
                    '--target', bad_target, '--fw-version', '1.0.0.0', '--out', bad_out
                ], capture_output=True, text=True)
                assert bad_res.returncode != 0, f"非法目标 {bad_target} 必须拒绝"
                assert not os.path.exists(bad_out)

            # 6. 手工构造 target_id = 0 的容器在 inspect/info 阶段必须拒绝
            zero_tid = bytearray(open(auto_name, 'rb').read())
            zero_tid[20:22] = (0).to_bytes(2, 'little')
            zero_tid[144:148] = (binascii.crc32(zero_tid[:144]) & 0xffffffff).to_bytes(4, 'little')
            zero_path = os.path.join(tmpdir, 'zero-tid.efw')
            open(zero_path, 'wb').write(zero_tid)
            assert subprocess.run([sys.executable, PACK_TOOL, 'info', zero_path], capture_output=True).returncode != 0
        finally:
            os.chdir(orig_cwd)
    print("  [PASS] T0005..TFFFF 扩展目标双射编码、31B 预算与歧义拦截")


def test_config_and_ascii_output():
    """验证 --config / ecat-efw.json 自动读取、--overwrite 及纯 ASCII 单行输出。"""
    import json
    with tempfile.TemporaryDirectory() as tmpdir:
        bin_path = os.path.join(tmpdir, 'app.bin')
        with open(bin_path, 'wb') as f:
            f.write(b'\xAA\xBB\xCC\xDD' * 16)
        cfg_path = os.path.join(tmpdir, 'ecat-efw.json')
        with open(cfg_path, 'w', encoding='utf-8') as f:
            json.dump({
                'project_id': '0x10010001',
                'project_name': 'NAC',
                'hardware_id': '0x00000001',
                'hw_ver': 2,
                'target': 'MCU',
                'overwrite': True,
            }, f)
        orig_cwd = os.getcwd()
        os.chdir(tmpdir)
        try:
            res = subprocess.run(
                [sys.executable, PACK_TOOL, 'pack', '-i', 'app.bin', '-v', '1.0.0.0'],
                capture_output=True, text=True,
            )
            assert res.returncode == 0, res.stderr
            assert res.stdout.isascii() and '[ecat-efw] Packed: NAC_MCU_V1.0.0.0.efw' in res.stdout
            # Repeat pack with overwrite=True in config must succeed
            res2 = subprocess.run(
                [sys.executable, PACK_TOOL, 'pack', '--config', cfg_path, '-i', 'app.bin', '-v', '1.0.0.0'],
                capture_output=True, text=True,
            )
            assert res2.returncode == 0, res2.stderr
        finally:
            os.chdir(orig_cwd)
    with tempfile.TemporaryDirectory() as tmpdir_zero:
        bin_zero = os.path.join(tmpdir_zero, 'app.bin')
        with open(bin_zero, 'wb') as f:
            f.write(b'\x12\x34\x56\x78' * 8)
        orig_cwd = os.getcwd()
        os.chdir(tmpdir_zero)
        try:
            res_zero = subprocess.run(
                [sys.executable, PACK_TOOL, 'pack', '-i', 'app.bin'],
                capture_output=True, text=True,
            )
            assert res_zero.returncode == 0, res_zero.stderr
            assert '[ecat-efw] Packed: PROJECT_MCU_V1.0.0.0.efw' in res_zero.stdout
            assert os.path.isfile(os.path.join(tmpdir_zero, 'PROJECT_MCU_V1.0.0.0.efw'))
        finally:
            os.chdir(orig_cwd)
    print("  [PASS] --config / ecat-efw.json 精简参数、零配置默认值、--overwrite 与纯 ASCII 单行输出")


if __name__ == '__main__':
    print("--- 运行 Python efw_pack 工具测试 ---")
    test_overwrite_write_failure_preserves_output()
    test_overwrite_symlink_rejection()
    version = subprocess.run([sys.executable, PACK_TOOL, '--version'], capture_output=True, text=True)
    assert version.returncode == 0 and 'development' in version.stdout and 'unavailable' in version.stdout
    help_result = subprocess.run([sys.executable, PACK_TOOL, '--help'], capture_output=True, text=True)
    assert help_result.returncode == 0 and 'info' in help_result.stdout
    test_positive_cross_check()
    test_filename_generator()
    test_empty_payload_rejected_without_output()
    test_foe_packet_size_padding()
    test_signed_package_round_trip()
    test_extended_targets_t0005_to_tffff()
    test_config_and_ascii_output()
    print("--- Python efw_pack 工具测试全部通过 ---")
