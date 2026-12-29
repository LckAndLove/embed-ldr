use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use embed_ldr_packager_lib::core::{efw, esi2sii, merge, profiles};
use embed_ldr_packager_lib::types::{
    EsiConvertRequest, MergeConfig, MergeRequest, MergeSegmentInput, MergeWordInput,
    PackPreviewRequest, PackRequest, ProfileConfig, SavedProfile,
};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn find_python312() -> String {
    if let Ok(py) = std::env::var("PYTHON") {
        if !py.trim().is_empty() {
            return py;
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let uv_py = PathBuf::from(home)
            .join(".local/share/uv/python/cpython-3.12-macos-aarch64-none/bin/python3.12");
        if uv_py.is_file() {
            return uv_py.to_string_lossy().into_owned();
        }
    }
    #[cfg(windows)]
    {
        "python".to_string()
    }
    #[cfg(not(windows))]
    {
        "python3".to_string()
    }
}

fn run_python(args: &[&str]) {
    let py = find_python312();
    let output = Command::new(&py)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("failed to invoke {}: {}", py, e));
    assert!(
        output.status.success(),
        "python command {:?} failed:\nstdout: {}\nstderr: {}",
        args,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

#[test]
fn test_ed25519ph_golden_fixture_and_signing_verification() {
    let root = repo_root();
    let fixture_path = root.join("tests/fixtures/efw-v2-ed25519ph-monocypher.efw");
    let fixture_bytes = fs::read(&fixture_path).expect("fixture must exist");

    let tmp = tempfile::tempdir().unwrap();
    let seed: Vec<u8> = (0u8..32u8).collect();
    let wrong_seed: Vec<u8> = (1u8..33u8).collect();
    let payload: Vec<u8> = (0..257).map(|i| ((i * 13 + 7) & 0xFF) as u8).collect();

    let seed_path = tmp.path().join("seed.bin");
    let seed_hex_path = tmp.path().join("seed.hex");
    let wrong_seed_path = tmp.path().join("wrong-seed.bin");
    let payload_path = tmp.path().join("payload.bin");
    let pub_path = tmp.path().join("trusted.pub");
    let wrong_pub_path = tmp.path().join("wrong.pub");
    let out_efw = tmp.path().join("SERVO_DRV_MCU_V2.3.4.5.efw");

    fs::write(&seed_path, &seed).unwrap();
    fs::write(&seed_hex_path, format!("  {}\n", hex::encode(&seed))).unwrap();
    fs::write(&wrong_seed_path, &wrong_seed).unwrap();
    fs::write(&payload_path, &payload).unwrap();

    // Pack with Rust Ed25519ph and compare byte-for-byte against Monocypher/PyNaCl golden vector
    let pack_res = efw::pack_efw(&PackRequest {
        bin_path: payload_path.to_string_lossy().into_owned(),
        project_name: "SERVO_DRV".to_string(),
        project_id: "0x10010001".to_string(),
        hardware_id: "1".to_string(),
        hw_ver_min: 1,
        hw_ver_max: 1,
        target: "MCU".to_string(),
        fw_version: "2.3.4.5".to_string(),
        min_allow_version: "1.0.0.0".to_string(),
        foe_packet_size: 0,
        out_path: Some(out_efw.to_string_lossy().into_owned()),
        out_dir: None,
        overwrite: false,
        signing_key_path: Some(seed_path.to_string_lossy().into_owned()),
        public_key_out_path: Some(pub_path.to_string_lossy().into_owned()),
    })
    .expect("pack_efw signed should succeed");

    let rust_bytes = fs::read(&out_efw).unwrap();
    assert_eq!(
        rust_bytes, fixture_bytes,
        "Rust Ed25519ph EFW v2 bytes must byte-match tests/fixtures/efw-v2-ed25519ph-monocypher.efw"
    );
    assert!(pack_res.signed);
    assert_eq!(fs::metadata(&pub_path).unwrap().len(), 32);

    // Derive public key from ASCII hex seed & ensure identical key_id/pubkey
    let derived = efw::derive_public_key(seed_hex_path.to_str().unwrap(), None).unwrap();
    assert_eq!(Some(derived.key_id_hex.clone()), pack_res.key_id_hex);
    assert_eq!(hex::decode(&derived.public_key_hex).unwrap(), fs::read(&pub_path).unwrap());

    // Refuse overwriting existing public key
    assert!(efw::derive_public_key(
        seed_path.to_str().unwrap(),
        Some(pub_path.to_str().unwrap())
    )
    .is_err());

    // Derive wrong public key for negative test
    efw::derive_public_key(
        wrong_seed_path.to_str().unwrap(),
        Some(wrong_pub_path.to_str().unwrap()),
    )
    .unwrap();

    // Inspect without public key -> present_unverified
    let insp_unver = efw::inspect_efw(out_efw.to_str().unwrap(), None, None).unwrap();
    assert_eq!(insp_unver.signature_status, "present_unverified");
    assert_eq!(insp_unver.filename_match_status, "ok");

    // Inspect with matching public key + matching profile -> verified & profile passed
    let expected_prof = ProfileConfig {
        project_name: "SERVO_DRV".to_string(),
        project_id: "0x10010001".to_string(),
        hardware_id: "0x00000001".to_string(),
        hw_ver_min: 1,
        hw_ver_max: 1,
        target: "MCU".to_string(),
        fw_version: "2.3.4.5".to_string(),
        min_allow_version: "1.0.0.0".to_string(),
        foe_packet_size: 0,
    };
    let insp_ok = efw::inspect_efw(
        out_efw.to_str().unwrap(),
        Some(pub_path.to_str().unwrap()),
        Some(&expected_prof),
    )
    .unwrap();
    assert_eq!(insp_ok.signature_status, "verified");
    assert!(insp_ok.profile_check.as_ref().unwrap().passed);

    // Inspect with wrong public key -> invalid (Key ID mismatch)
    let insp_wrong = efw::inspect_efw(
        out_efw.to_str().unwrap(),
        Some(wrong_pub_path.to_str().unwrap()),
        None,
    )
    .unwrap();
    assert_eq!(insp_wrong.signature_status, "invalid");

    // Tamper signature byte (recomputing header CRC) -> invalid signature
    let mut bad_sig = rust_bytes.clone();
    bad_sig[80] ^= 0x01;
    let new_hcrc = efw::crc32_ieee(&bad_sig[0..144]);
    bad_sig[144..148].copy_from_slice(&new_hcrc.to_le_bytes());
    let bad_sig_path = tmp.path().join("bad_sig.efw");
    fs::write(&bad_sig_path, &bad_sig).unwrap();
    let insp_bad_sig = efw::inspect_efw(
        bad_sig_path.to_str().unwrap(),
        Some(pub_path.to_str().unwrap()),
        None,
    )
    .unwrap();
    assert_eq!(insp_bad_sig.signature_status, "invalid");

    // Unpack with valid public key succeeds; unpack with bad signature or wrong key fails
    let extracted = tmp.path().join("extracted.bin");
    let unpack_res = efw::unpack_efw(
        out_efw.to_str().unwrap(),
        extracted.to_str().unwrap(),
        false,
        Some(pub_path.to_str().unwrap()),
    )
    .unwrap();
    assert_eq!(unpack_res.payload_length, payload.len() as u64);
    assert_eq!(fs::read(&extracted).unwrap(), payload);

    let bad_extract = tmp.path().join("should_not_exist.bin");
    assert!(efw::unpack_efw(
        bad_sig_path.to_str().unwrap(),
        bad_extract.to_str().unwrap(),
        false,
        Some(pub_path.to_str().unwrap()),
    )
    .is_err());
    assert!(!bad_extract.exists());
}

#[test]
fn test_efw_pack_byte_identical_with_python_cli() {
    let root = repo_root();
    let efw_py = root.join("tools/efw_pack.py");
    let tmp = tempfile::tempdir().unwrap();

    // 364 bytes + 148 header = 512 bytes (exact multiple of 512 to exercise padding)
    let payload_364 = vec![0xAAu8; 364];
    let bin_path = tmp.path().join("p364.bin");
    fs::write(&bin_path, &payload_364).unwrap();

    let cases: &[(&str, &str, u32, usize)] = &[
        ("mcu_nopad", "MCU", 0, 0),
        ("mcu_pad512", "MCU", 512, 1),
        ("sii_pad512", "SII", 512, 2),
        ("custom_t002a", "T002A", 512, 1),
        ("custom_tffff", "TFFFF", 512, 1),
    ];

    for (name, target, pkt_size, expected_pad) in cases {
        let py_out = tmp.path().join(format!("{}_py.efw", name));
        let rs_out = tmp.path().join(format!("{}_rs.efw", name));

        run_python(&[
            efw_py.to_str().unwrap(),
            "pack",
            "--bin",
            bin_path.to_str().unwrap(),
            "--project-id",
            "0x10010001",
            "--project-name",
            "SERVO_DRV",
            "--hardware-id",
            "0x00000001",
            "--hw-ver-min",
            "1",
            "--hw-ver-max",
            "3",
            "--target",
            target,
            "--fw-version",
            "1.2.3.4",
            "--min-allow-version",
            "1.0.0.0",
            "--foe-packet-size",
            &pkt_size.to_string(),
            "--out",
            py_out.to_str().unwrap(),
        ]);

        let rs_res = efw::pack_efw(&PackRequest {
            bin_path: bin_path.to_string_lossy().into_owned(),
            project_name: "SERVO_DRV".to_string(),
            project_id: "0x10010001".to_string(),
            hardware_id: "0x00000001".to_string(),
            hw_ver_min: 1,
            hw_ver_max: 3,
            target: (*target).to_string(),
            fw_version: "1.2.3.4".to_string(),
            min_allow_version: "1.0.0.0".to_string(),
            foe_packet_size: *pkt_size,
            out_path: Some(rs_out.to_string_lossy().into_owned()),
            out_dir: None,
            overwrite: false,
            signing_key_path: None,
            public_key_out_path: None,
        })
        .unwrap_or_else(|e| panic!("case {} failed: {}", name, e));

        assert_eq!(rs_res.padding_bytes, *expected_pad);
        assert_eq!(
            fs::read(&rs_out).unwrap(),
            fs::read(&py_out).unwrap(),
            "case {} must be byte-identical to tools/efw_pack.py",
            name
        );
    }

    // Export ecat-efw.json from Rust, then feed to Python CLI `-c` and verify byte equality
    let cfg = ProfileConfig {
        project_name: "NAC".to_string(),
        project_id: "0x10010001".to_string(),
        hardware_id: "0x00000002".to_string(),
        hw_ver_min: 2,
        hw_ver_max: 4,
        target: "T002A".to_string(),
        fw_version: "2.1.0.3".to_string(),
        min_allow_version: "1.0.0.0".to_string(),
        foe_packet_size: 512,
    };
    let json_path = tmp.path().join("ecat-efw.json");
    efw::export_efw_json(json_path.to_str().unwrap(), &cfg, false).unwrap();

    // Verify nearby detection picks it up
    let nearby = efw::detect_nearby_efw_json(bin_path.to_str().unwrap())
        .unwrap()
        .expect("nearby ecat-efw.json should be detected");
    assert_eq!(nearby.config, cfg);

    let py_cfg_out = tmp.path().join("cfg_py.efw");
    let rs_cfg_out = tmp.path().join("cfg_rs.efw");
    run_python(&[
        efw_py.to_str().unwrap(),
        "pack",
        "-c",
        json_path.to_str().unwrap(),
        "-i",
        bin_path.to_str().unwrap(),
        "-o",
        py_cfg_out.to_str().unwrap(),
    ]);
    efw::pack_efw(&PackRequest {
        bin_path: bin_path.to_string_lossy().into_owned(),
        project_name: cfg.project_name.clone(),
        project_id: cfg.project_id.clone(),
        hardware_id: cfg.hardware_id.clone(),
        hw_ver_min: cfg.hw_ver_min,
        hw_ver_max: cfg.hw_ver_max,
        target: cfg.target.clone(),
        fw_version: cfg.fw_version.clone(),
        min_allow_version: cfg.min_allow_version.clone(),
        foe_packet_size: cfg.foe_packet_size,
        out_path: Some(rs_cfg_out.to_string_lossy().into_owned()),
        out_dir: None,
        overwrite: false,
        signing_key_path: None,
        public_key_out_path: None,
    })
    .unwrap();
    assert_eq!(fs::read(&rs_cfg_out).unwrap(), fs::read(&py_cfg_out).unwrap());

    // Safe I/O: refusing overwrite of input file & refusing overwrite when overwrite=false
    assert!(efw::pack_efw(&PackRequest {
        bin_path: bin_path.to_string_lossy().into_owned(),
        project_name: "SERVO_DRV".to_string(),
        project_id: "1".to_string(),
        hardware_id: "1".to_string(),
        hw_ver_min: 1,
        hw_ver_max: 1,
        target: "MCU".to_string(),
        fw_version: "1.0.0.0".to_string(),
        min_allow_version: "0".to_string(),
        foe_packet_size: 0,
        out_path: Some(bin_path.to_string_lossy().into_owned()),
        out_dir: None,
        overwrite: true,
        signing_key_path: None,
        public_key_out_path: None,
    })
    .is_err());
    assert_eq!(fs::read(&bin_path).unwrap(), payload_364);

    // Preview validation: 31B filename limit & strict target rejection
    let preview = efw::preview_pack(&PackPreviewRequest {
        bin_path: Some(bin_path.to_string_lossy().into_owned()),
        project_name: "VERY_LONG_PROJECT_NAME".to_string(),
        project_id: "0x10010001".to_string(),
        hardware_id: "1".to_string(),
        hw_ver_min: 1,
        hw_ver_max: 1,
        target: "T002A".to_string(),
        fw_version: "1.2.3.4".to_string(),
        min_allow_version: "0".to_string(),
        foe_packet_size: 512,
        max_size_bytes: Some(256),
        out_dir: None,
        custom_out_path: None,
    });
    assert!(!preview.filename_valid);
    assert!(preview.filename_bytes > 31);
    assert!(!preview.errors.is_empty());
    assert!(!preview.warnings.is_empty());

    for bad_target in ["0", "65536", "T0001", "T0004", "T002a", "t002A", "T2A", "mcu", "APP"] {
        assert!(
            efw::parse_target_id(bad_target).is_err(),
            "bad target {} must be rejected",
            bad_target
        );
    }
}

#[test]
fn test_fw_merge_byte_identical_with_python_cli() {
    let root = repo_root();
    let efw_py = root.join("tools/efw_pack.py");
    let tmp = tempfile::tempdir().unwrap();

    let boot_data: Vec<u8> = [0x11u8, 0x22, 0x33, 0x44].repeat(16);
    let app_data: Vec<u8> = [0xAAu8, 0xBB, 0xCC, 0xDD].repeat(32);

    let boot_bin = tmp.path().join("boot.bin");
    let app_hex = tmp.path().join("app.hex");
    fs::write(&boot_bin, &boot_data).unwrap();
    fs::write(&app_hex, merge::encode_intel_hex(&[(0x0801_0000, app_data.clone())], 16)).unwrap();

    // Test both LE (default) and BE with custom fill byte
    for &(big_endian, fill_byte, tag) in &[(false, 0xFFu8, "le_ff"), (true, 0x00u8, "be_00")] {
        let py_hex = tmp.path().join(format!("py_{}.hex", tag));
        let py_bin = tmp.path().join(format!("py_{}.bin", tag));
        let rs_hex = tmp.path().join(format!("rs_{}.hex", tag));
        let rs_bin = tmp.path().join(format!("rs_{}.bin", tag));

        let boot_spec = format!("0x08000000={}", boot_bin.display());
        let fill_str = format!("0x{:02X}", fill_byte);
        let mut py_args = vec![
            efw_py.to_str().unwrap(),
            "merge",
            "--segment",
            &boot_spec,
            "--segment",
            app_hex.to_str().unwrap(),
            "--word",
            "0x080E0000=0x4E414346",
            "--hex-out",
            py_hex.to_str().unwrap(),
            "--bin-out",
            py_bin.to_str().unwrap(),
            "--flash-base",
            "0x08000000",
            "--flash-size",
            "0x00100000",
            "--fill",
            &fill_str,
        ];
        if big_endian {
            py_args.push("--big-endian");
        }
        run_python(&py_args);

        let req = MergeRequest {
            config: MergeConfig {
                segments: vec![
                    MergeSegmentInput {
                        id: "seg-1".to_string(),
                        path: boot_bin.to_string_lossy().into_owned(),
                        addr: Some("0x08000000".to_string()),
                    },
                    MergeSegmentInput {
                        id: "seg-2".to_string(),
                        path: app_hex.to_string_lossy().into_owned(),
                        addr: None,
                    },
                ],
                words: vec![MergeWordInput {
                    id: "word-1".to_string(),
                    addr: "0x080E0000".to_string(),
                    value: "0x4E414346".to_string(),
                }],
                big_endian,
                flash_base: Some("0x08000000".to_string()),
                flash_size: Some("0x00100000".to_string()),
                fill: fill_byte,
                hex_out: Some(rs_hex.to_string_lossy().into_owned()),
                bin_out: Some(rs_bin.to_string_lossy().into_owned()),
            },
            overwrite: false,
        };

        let analysis = merge::analyze_merge(&req).unwrap();
        assert!(analysis.valid);
        assert_eq!(analysis.regions.len(), 3);
        assert!(analysis.overlaps.is_empty());
        assert!(analysis.out_of_bounds.is_empty());

        let res = merge::execute_merge(&req).unwrap();
        assert_eq!(res.segment_count, 3);
        assert_eq!(fs::read(&rs_hex).unwrap(), fs::read(&py_hex).unwrap());
        assert_eq!(fs::read(&rs_bin).unwrap(), fs::read(&py_bin).unwrap());
    }

    // Verify overlap & OOB diagnostics in analyze_merge
    let bad_req = MergeRequest {
        config: MergeConfig {
            segments: vec![MergeSegmentInput {
                id: "s1".to_string(),
                path: boot_bin.to_string_lossy().into_owned(),
                addr: Some("0x08000000".to_string()),
            }],
            words: vec![
                MergeWordInput {
                    id: "w1".to_string(),
                    addr: "0x08000010".to_string(), // overlaps boot_bin [0x08000000, 0x08000040)
                    value: "0x12345678".to_string(),
                },
                MergeWordInput {
                    id: "w2".to_string(),
                    addr: "0x08100000".to_string(), // OOB for 1MiB flash
                    value: "0xDEADBEEF".to_string(),
                },
            ],
            big_endian: false,
            flash_base: Some("0x08000000".to_string()),
            flash_size: Some("0x00100000".to_string()),
            fill: 0xFF,
            hex_out: None,
            bin_out: None,
        },
        overwrite: false,
    };
    let bad_analysis = merge::analyze_merge(&bad_req).unwrap();
    assert!(!bad_analysis.valid);
    assert_eq!(bad_analysis.overlaps.len(), 1);
    assert_eq!(bad_analysis.out_of_bounds.len(), 1);

    // Export ecat-merge.json from Rust, import back & run through Python CLI
    let merge_json = tmp.path().join("ecat-merge.json");
    let cfg_hex_out = tmp.path().join("from_cfg.hex");
    let export_cfg = MergeConfig {
        segments: vec![
            MergeSegmentInput {
                id: "seg-1".to_string(),
                path: boot_bin.to_string_lossy().into_owned(),
                addr: Some("0x08000000".to_string()),
            },
            MergeSegmentInput {
                id: "seg-2".to_string(),
                path: app_hex.to_string_lossy().into_owned(),
                addr: None,
            },
        ],
        words: vec![MergeWordInput {
            id: "word-1".to_string(),
            addr: "0x080E0000".to_string(),
            value: "0x4E414346".to_string(),
        }],
        big_endian: false,
        flash_base: Some("0x08000000".to_string()),
        flash_size: Some("0x00100000".to_string()),
        fill: 0xFF,
        hex_out: Some(cfg_hex_out.to_string_lossy().into_owned()),
        bin_out: None,
    };
    merge::export_merge_json(merge_json.to_str().unwrap(), &export_cfg, false).unwrap();
    let reimported = merge::import_merge_json(merge_json.to_str().unwrap()).unwrap();
    assert_eq!(reimported, export_cfg);

    run_python(&[
        efw_py.to_str().unwrap(),
        "merge",
        "-c",
        merge_json.to_str().unwrap(),
    ]);
    assert_eq!(
        fs::read(&cfg_hex_out).unwrap(),
        fs::read(tmp.path().join("rs_le_ff.hex")).unwrap()
    );
}

const SAMPLE_ESI_XML: &str = r##"<?xml version="1.0" encoding="utf-8"?>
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
            <ShiftTimeSync0>500000</ShiftTimeSync0>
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
"##;

#[test]
fn test_esi2sii_byte_identical_with_python_cli() {
    let root = repo_root();
    let esi_py = root.join("tools/esi2sii.py");
    let tmp = tempfile::tempdir().unwrap();

    let esi_path = tmp.path().join("NAC_CoE_ESI.xml");
    fs::write(&esi_path, SAMPLE_ESI_XML).unwrap();

    let devices = esi2sii::parse_esi_devices(esi_path.to_str().unwrap()).unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].name, "NAC EtherCAT Slave");
    assert_eq!(devices[0].type_name, "NAC_SERVO");
    assert_eq!(devices[0].product_code, "0x12340001");
    assert_eq!(devices[0].revision_no, "0x00010002");

    let py_bin = tmp.path().join("py_sii.bin");
    let py_hdr = tmp.path().join("py_sii.h");
    let rs_bin = tmp.path().join("rs_sii.bin");
    let rs_hdr = tmp.path().join("rs_sii.h");

    run_python(&[
        esi_py.to_str().unwrap(),
        esi_path.to_str().unwrap(),
        "--serial",
        "0x20261201",
        "--bin-out",
        py_bin.to_str().unwrap(),
        "--c-header-out",
        py_hdr.to_str().unwrap(),
    ]);

    let res = esi2sii::convert_esi_to_sii(&EsiConvertRequest {
        esi_path: esi_path.to_string_lossy().into_owned(),
        device_selector: None,
        eeprom_size: None,
        serial: 0x2026_1201,
        symbol: "g_ecat_sii_image".to_string(),
        bin_out_path: Some(rs_bin.to_string_lossy().into_owned()),
        c_header_out_path: Some(rs_hdr.to_string_lossy().into_owned()),
        compare_bin_path: Some(py_bin.to_string_lossy().into_owned()),
        ignore_serial: false,
        semantic_compare: false,
    })
    .unwrap();

    assert_eq!(res.sii_size, 2048);
    assert_eq!(res.compare_passed, Some(true));
    assert_eq!(
        fs::read(&rs_bin).unwrap(),
        fs::read(&py_bin).unwrap(),
        "SII BIN must match tools/esi2sii.py byte-for-byte"
    );
    assert_eq!(
        fs::read_to_string(&rs_hdr).unwrap(),
        fs::read_to_string(&py_hdr).unwrap(),
        "SII C header must match tools/esi2sii.py byte-for-byte"
    );

    // Test <Eeprom><BootStrap> raw hex + <Sm> Standard mailbox fallback + ignore_serial compare
    let alt_xml = SAMPLE_ESI_XML
        .replace(
            r##"<BootStrap RecvStart="#x1000" RecvLength="128" SendStart="#x1080" SendLength="128"/>"##,
            "",
        )
        .replace(
            r##"<Standard RecvStart="#x1000" RecvLength="128" SendStart="#x1080" SendLength="128"/>"##,
            "",
        )
        .replace(
            "<ConfigData>0506034464000000000000000000</ConfigData>",
            "<ConfigData>0506034464000000000000000000</ConfigData>\n          <BootStrap>0010800080108000</BootStrap>",
        );
    let alt_esi = tmp.path().join("alt.xml");
    fs::write(&alt_esi, alt_xml).unwrap();
    let alt_py_bin = tmp.path().join("alt_py.bin");
    let alt_rs_bin = tmp.path().join("alt_rs.bin");
    run_python(&[
        esi_py.to_str().unwrap(),
        alt_esi.to_str().unwrap(),
        "--bin-out",
        alt_py_bin.to_str().unwrap(),
    ]);
    let alt_res = esi2sii::convert_esi_to_sii(&EsiConvertRequest {
        esi_path: alt_esi.to_string_lossy().into_owned(),
        device_selector: None,
        eeprom_size: None,
        serial: 0xCAFE_BABE,
        symbol: "g_ecat_sii_image".to_string(),
        bin_out_path: Some(alt_rs_bin.to_string_lossy().into_owned()),
        c_header_out_path: None,
        compare_bin_path: Some(alt_py_bin.to_string_lossy().into_owned()),
        ignore_serial: true,
        semantic_compare: true,
    })
    .unwrap();
    assert_eq!(alt_res.compare_passed, Some(true));
    // Re-run with serial=0 -> exact byte equality
    let (img0, _) = esi2sii::build_sii_image(Path::new(&alt_esi), None, None, 0).unwrap();
    assert_eq!(img0, fs::read(&alt_py_bin).unwrap());
}

#[test]
fn test_profiles_crud_and_no_private_key_persistence() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();

    // First call seeds starter profile
    let list1 = profiles::list_profiles_in(dir).unwrap();
    assert_eq!(list1.len(), 1);
    let starter_id = list1[0].id.clone();

    // Add two profiles back-to-back (even within same millisecond -> distinct IDs)
    let created = profiles::save_profile_in(
        dir,
        SavedProfile {
            id: "".to_string(),
            label: "产线伺服 V2 (SOES)".to_string(),
            stack_hint: "soes".to_string(),
            max_size_bytes: Some(524_288),
            trusted_public_key_path: Some("/path/to/public.bin".to_string()),
            config: ProfileConfig {
                project_name: "NAC_DRV".to_string(),
                project_id: "0x20020001".to_string(),
                hardware_id: "0x00000002".to_string(),
                hw_ver_min: 1,
                hw_ver_max: 2,
                target: "MCU".to_string(),
                fw_version: "2.0.0.0".to_string(),
                min_allow_version: "1.0.0.0".to_string(),
                foe_packet_size: 116,
            },
        },
    )
    .unwrap();
    assert!(!created.id.is_empty());

    let mut second_req = created.clone();
    second_req.id.clear();
    second_req.label = "产线伺服 V2 备份".to_string();
    let created2 = profiles::save_profile_in(dir, second_req).unwrap();
    assert_ne!(created.id, created2.id);

    let list2 = profiles::list_profiles_in(dir).unwrap();
    assert_eq!(list2.len(), 3);

    // Update existing profile
    let mut updated_req = created.clone();
    updated_req.label = "产线伺服 V2.1".to_string();
    profiles::save_profile_in(dir, updated_req).unwrap();
    let list3 = profiles::list_profiles_in(dir).unwrap();
    assert_eq!(list3.len(), 3);
    assert_eq!(list3[1].label, "产线伺服 V2.1");

    // Delete all profiles cleanly (must stay empty without resurrecting starter)
    profiles::delete_profile_in(dir, &starter_id).unwrap();
    profiles::delete_profile_in(dir, &created.id).unwrap();
    profiles::delete_profile_in(dir, &created2.id).unwrap();
    let list4 = profiles::list_profiles_in(dir).unwrap();
    assert!(list4.is_empty());

    // Confirm no private/signing key field exists in persisted JSON
    let persisted = fs::read_to_string(dir.join("profiles.json")).unwrap();
    assert!(!persisted.contains("signingKey"));
}
