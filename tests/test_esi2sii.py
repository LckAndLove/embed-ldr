#!/usr/bin/env python3
"""Unit and regression tests for tools/esi2sii.py."""

import os
import pathlib
import shutil
import struct
import subprocess
import sys
import tempfile
import time

ROOT = pathlib.Path(__file__).resolve().parents[1]
TOOL = ROOT / "tools" / "esi2sii.py"
EXE = pathlib.Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else None

SAMPLE_ESI_XML = """<?xml version="1.0" encoding="utf-8"?>
<EtherCATInfo>
  <Vendor>
    <Id>#x00000ABC</Id>
    <Name>NAC Robotics</Name>
  </Vendor>
  <Descriptions>
    <Devices>
      <Device Physics="YY">
        <Type ProductCode="#x12340001" RevisionNo="#x00010002">NAC_SERVO</Type>
        <Name>NAC EtherCAT Slave</Name>
        <GroupType>Drives</GroupType>
        <CurrentOnEBus>120</CurrentOnEBus>
        <Fmmu>Outputs</Fmmu>
        <Fmmu>Inputs</Fmmu>
        <Fmmu>MBoxState</Fmmu>
        <Sm StartAddress="#x1000" DefaultSize="128" ControlByte="#x26" Enable="1">MBoxOut</Sm>
        <Sm StartAddress="#x1080" DefaultSize="128" ControlByte="#x22" Enable="1">MBoxIn</Sm>
        <Sm StartAddress="#x1100" DefaultSize="4" ControlByte="#x24" Enable="1">Outputs</Sm>
        <Sm StartAddress="#x1200" DefaultSize="4" ControlByte="#x20" Enable="1">Inputs</Sm>
        <RxPdo Fixed="1" Mandatory="1" Sm="2">
          <Index>#x1600</Index>
          <Name>RxPDO-Map</Name>
          <Entry>
            <Index>#x7000</Index>
            <SubIndex>1</SubIndex>
            <BitLen>32</BitLen>
            <Name>TargetPos</Name>
            <DataType>DINT</DataType>
          </Entry>
        </RxPdo>
        <TxPdo Fixed="1" Mandatory="1" Sm="3">
          <Index>#x1A00</Index>
          <Name>TxPDO-Map</Name>
          <Entry>
            <Index>#x6000</Index>
            <SubIndex>1</SubIndex>
            <BitLen>32</BitLen>
            <Name>ActualPos</Name>
            <DataType>DINT</DataType>
          </Entry>
        </TxPdo>
        <Mailbox>
          <BootStrap RecvStart="#x1000" RecvLength="128" SendStart="#x1080" SendLength="128"/>
          <Standard RecvStart="#x1000" RecvLength="128" SendStart="#x1080" SendLength="128"/>
          <CoE SdoInfo="1" PdoAssign="1" PdoConfig="0" PdoUpload="1" CompleteAccess="1"/>
          <FoE/>
        </Mailbox>
        <Dc>
          <OpMode>
            <Name>SM-Synchronous</Name>
            <Desc>SM Sync</Desc>
            <AssignActivate>#x0000</AssignActivate>
            <CycleTimeSync0 Factor="1">0</CycleTimeSync0>
            <ShiftTimeSync0>0</ShiftTimeSync0>
            <CycleTimeSync1 Factor="1">0</CycleTimeSync1>
            <ShiftTimeSync1>0</ShiftTimeSync1>
          </OpMode>
          <OpMode>
            <Name>DC</Name>
            <Desc>DC Sync0</Desc>
            <AssignActivate>#x0300</AssignActivate>
            <CycleTimeSync0 Factor="1">1000000</CycleTimeSync0>
            <ShiftTimeSync0>50000</ShiftTimeSync0>
            <CycleTimeSync1 Factor="1">0</CycleTimeSync1>
            <ShiftTimeSync1>0</ShiftTimeSync1>
          </OpMode>
        </Dc>
        <Eeprom>
          <ByteSize>2048</ByteSize>
          <ConfigData>0506034464000000000000000000</ConfigData>
        </Eeprom>
      </Device>
    </Devices>
  </Descriptions>
</EtherCATInfo>
"""

MULTI_DEVICE_ESI_XML = SAMPLE_ESI_XML.replace(
    "      </Device>",
    """      </Device>
      <Device Physics="YY">
        <Type ProductCode="#x12340002" RevisionNo="#x00020000">NAC_IO</Type>
        <Name>NAC IO Module</Name>
        <Eeprom>
          <ByteSize>2048</ByteSize>
          <ConfigData>0506034464000000000000000000</ConfigData>
        </Eeprom>
      </Device>""",
)


def run_cli(*args: str, check: bool = True) -> subprocess.CompletedProcess:
    cmd = [str(EXE)] if EXE is not None else [sys.executable, str(TOOL)]
    return subprocess.run(
        [*cmd, *args],
        capture_output=True,
        text=True,
        check=check,
    )


def parse_categories(bin_data: bytes) -> dict[int, bytes]:
    off = 0x0080
    cats: dict[int, bytes] = {}
    while off + 2 <= len(bin_data):
        cat_type = struct.unpack_from("<H", bin_data, off)[0]
        if cat_type == 0xFFFF:
            assert all(b == 0xFF for b in bin_data[off + 2 :]), "Unused EEPROM bytes must be 0xFF"
            return cats
        word_len = struct.unpack_from("<H", bin_data, off + 2)[0]
        payload_start = off + 4
        payload_end = payload_start + word_len * 2
        assert payload_end <= len(bin_data), f"Category 0x{cat_type:04X} overflows image"
        cats[cat_type] = bin_data[payload_start:payload_end]
        off = payload_end
    raise AssertionError("Missing 0xFFFF end marker in SII image")


def main() -> None:
    with tempfile.TemporaryDirectory(prefix="esi2sii-test-") as tmp:
        tmp_path = pathlib.Path(tmp)
        esi_file = tmp_path / "NAC_CoE_ESI.xml"
        esi_file.write_text(SAMPLE_ESI_XML, encoding="utf-8")

        bin_out = tmp_path / "nac_sii.bin"
        hdr_out = tmp_path / "nac_sii_image.h"

        # 0. Check --version and --help
        ver = run_cli("--version")
        assert ver.stdout.strip().startswith("esi2sii ") and "(built " in ver.stdout
        hlp = run_cli("--help")
        assert "--bin-out" in hlp.stdout and "--c-header-out" in hlp.stdout

        # 1. Generate 2048-byte BIN and C header
        run_cli(str(esi_file), "--bin-out", str(bin_out), "--c-header-out", str(hdr_out), "--if-newer")
        sii = bin_out.read_bytes()
        assert len(sii) == 2048, f"Expected 2048 bytes, got {len(sii)}"

        # Header checks
        assert sii[0:14] == bytes.fromhex("0506034464000000000000000000")
        assert sii[0x0F] == 0x00
        vendor_id, prod_code, rev_no, serial_no = struct.unpack_from("<IIII", sii, 0x0010)
        assert (vendor_id, prod_code, rev_no, serial_no) == (0x00000ABC, 0x12340001, 0x00010002, 0)
        boot_mbx = struct.unpack_from("<HHHH", sii, 0x0028)
        std_mbx = struct.unpack_from("<HHHH", sii, 0x0030)
        assert boot_mbx == (0x1000, 128, 0x1080, 128)
        assert std_mbx == (0x1000, 128, 0x1080, 128)
        mbx_proto = struct.unpack_from("<H", sii, 0x0038)[0]
        assert mbx_proto == 0x000C  # CoE (0x04) | FoE (0x08)
        word_3e, word_3f = struct.unpack_from("<HH", sii, 0x007C)
        assert word_3e == 15  # (2048 / 128) - 1 = 16 Kbit - 1
        assert word_3f == 1

        # Category checks
        cats = parse_categories(sii)
        for required_cat in (0x000A, 0x001E, 0x0028, 0x0029, 0x0032, 0x0033, 0x003C):
            assert required_cat in cats, f"Missing category 0x{required_cat:04X}"
        assert len(cats[0x001E]) == 32
        assert len(cats[0x0029]) == 4 * 8
        assert len(cats[0x003C]) == 2 * 24

        # 2. Verify C header compiles and matches BIN byte-for-byte
        hdr_text = hdr_out.read_text(encoding="utf-8")
        assert "#include <stdint.h>" in hdr_text
        assert "static const uint8_t g_ecat_sii_image[2048]" in hdr_text
        c_check = tmp_path / "check_hdr.c"
        c_check.write_text(
            '#define _CRT_SECURE_NO_WARNINGS\n'
            '#include <stdio.h>\n'
            '#include "nac_sii_image.h"\n'
            'int main(int argc, char **argv) {\n'
            '    FILE *f;\n'
            '    if (argc < 2) return 2;\n'
            '    f = fopen(argv[1], "wb");\n'
            '    if (!f) return 3;\n'
            '    if (fwrite(g_ecat_sii_image, 1, sizeof(g_ecat_sii_image), f) != 2048) { fclose(f); return 1; }\n'
            '    return fclose(f) == 0 ? 0 : 4;\n'
            '}\n',
            encoding="utf-8",
        )
        cc = os.environ.get("CC", "clang")
        if shutil.which(cc) is not None:
            c_bin = tmp_path / "check_hdr_out.bin"
            subprocess.run([cc, "-std=c99", "-Wall", "-Wextra", "-Werror", "-I" + str(tmp_path), str(c_check), "-o", str(tmp_path / "check_hdr")], check=True)
            subprocess.run([str(tmp_path / "check_hdr"), str(c_bin)], check=True)
            assert c_bin.read_bytes() == sii, "C header array bytes do not match BIN output"
        else:
            print(f"SKIP: C compiler '{cc}' not found in PATH; skipping C header compile check")

        # 3. Verify idempotent write preserves mtime
        mtime_bin_before = bin_out.stat().st_mtime_ns
        mtime_hdr_before = hdr_out.stat().st_mtime_ns
        time.sleep(0.02)
        res_repeat = run_cli(str(esi_file), "--bin-out", str(bin_out), "--c-header-out", str(hdr_out), "--if-newer")
        assert "unchanged" in res_repeat.stdout
        assert bin_out.stat().st_mtime_ns == mtime_bin_before
        assert hdr_out.stat().st_mtime_ns == mtime_hdr_before

        # Changing serial updates output
        res_update = run_cli(str(esi_file), "--serial", "0x20261201", "--bin-out", str(bin_out), "--c-header-out", str(hdr_out), "--if-newer")
        assert "updated" in res_update.stdout
        assert struct.unpack_from("<I", bin_out.read_bytes(), 0x001C)[0] == 0x20261201

        # 4. Multi-device ESI requires --device and accepts name or index
        multi_esi = tmp_path / "multi.xml"
        multi_esi.write_text(MULTI_DEVICE_ESI_XML, encoding="utf-8")
        no_dev = run_cli(str(multi_esi), "--bin-out", str(tmp_path / "m.bin"), check=False)
        assert no_dev.returncode != 0
        run_cli(str(multi_esi), "--device", "NAC_IO", "--bin-out", str(tmp_path / "m2.bin"))
        m2 = (tmp_path / "m2.bin").read_bytes()
        assert struct.unpack_from("<I", m2, 0x0014)[0] == 0x12340002

        # 5. Capacity overflow must fail
        too_small = run_cli(str(esi_file), "--eeprom-size", "128", "--bin-out", str(tmp_path / "small.bin"), check=False)
        assert too_small.returncode != 0

        # 6. Byte-by-byte regression compare (simulate board-read BIN with programmed SerialNo)
        board_bin = tmp_path / "board_sii.bin"
        board_bytes = bytearray(sii)
        struct.pack_into("<I", board_bytes, 0x001C, 0xCAFEBABE)
        board_bin.write_bytes(bytes(board_bytes))

        cmp_fail = run_cli(str(esi_file), "--compare-bin", str(board_bin), check=False)
        assert cmp_fail.returncode != 0
        assert "0x001C" in cmp_fail.stderr
        run_cli(str(esi_file), "--compare-bin", str(board_bin), "--ignore-serial")

        # 7. LCK-9: <Eeprom><BootStrap> hex, 0x0040..0x0045=0xFF, Strings order, and semantic ref checks
        nac_esi_xml = SAMPLE_ESI_XML.replace(
            "<Name>NAC EtherCAT Slave</Name>",
            "<Name>NAC-CoE-Demo</Name>",
        ).replace(
            "<GroupType>Drives</GroupType>",
            "<GroupType>SSC_Device</GroupType>",
        ).replace(
            '<BootStrap RecvStart="#x1000" RecvLength="128" SendStart="#x1080" SendLength="128"/>\n          ',
            "",
        ).replace(
            '<Standard RecvStart="#x1000" RecvLength="128" SendStart="#x1080" SendLength="128"/>\n          ',
            "",
        ).replace(
            "<ConfigData>0506034464000000000000000000</ConfigData>",
            "<ConfigData>0506034464000000000000000000</ConfigData>\n          <BootStrap>0010800080108000</BootStrap>",
        )
        nac_esi = tmp_path / "NAC_CoE_ESI_real.xml"
        nac_esi.write_text(nac_esi_xml, encoding="utf-8")
        nac_bin = tmp_path / "nac_real_sii.bin"
        run_cli(str(nac_esi), "--bin-out", str(nac_bin))
        nac_bytes = nac_bin.read_bytes()
        assert nac_bytes[0x0028:0x0030] == bytes.fromhex("0010800080108000")
        assert nac_bytes[0x0030:0x0038] == bytes.fromhex("0010800080108000")
        assert nac_bytes[0x0040:0x0046] == b"\xFF" * 6

        sys.path.insert(0, str(ROOT / "tools"))
        import esi2sii as esi2sii_mod
        parsed = esi2sii_mod.parse_sii_image(nac_bytes)
        assert parsed["strings"][0] == "NAC-CoE-Demo"
        assert parsed["strings"][1] == "SSC_Device"
        assert parsed["general"]["name"] == "NAC-CoE-Demo"
        assert parsed["general"]["group"] == "SSC_Device"
        assert parsed["general"]["order"] == "NAC_SERVO"

        # Corrupt a string reference inside General category -> semantic compare must catch it
        bad_ref = bytearray(nac_bytes)
        # General category starts after Strings category; find General payload and swap GroupIdx/NameIdx
        off = 0x0080
        while off < len(bad_ref):
            ct, wl = struct.unpack_from("<HH", bad_ref, off)
            if ct == 0x001E:
                bad_ref[off + 4] = 99  # out-of-range string index
                break
            off += 4 + wl * 2
        bad_ref_bin = tmp_path / "bad_ref.bin"
        bad_ref_bin.write_bytes(bytes(bad_ref))
        bad_sem = run_cli(str(nac_esi), "--compare-bin", str(bad_ref_bin), "--semantic", check=False)
        assert bad_sem.returncode != 0

    print("PASS: esi2sii generates valid SII BIN/C header, supports idempotent writes and regression diff")


if __name__ == "__main__":
    main()
