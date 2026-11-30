#!/usr/bin/env python3
"""Check that an application-provided config controls public core layout."""
import os
import pathlib
import subprocess
import tempfile
import shutil

root = pathlib.Path(__file__).resolve().parents[1]
with tempfile.TemporaryDirectory(prefix='ecat-config-') as tmp:
    tmp_path = pathlib.Path(tmp)
    config = (root / 'include/ecat_foe_conf_template.h').read_text()
    config = config.replace('#define ECAT_FOE_MAX_WRITE_UNIT             256U',
                            '#define ECAT_FOE_MAX_WRITE_UNIT             512U')
    (tmp_path / 'ecat_foe_conf.h').write_text(config)
    source = tmp_path / 'check.c'
    source.write_text('#include "ecat_foe_core.h"\n'
                      'typedef char check_size[sizeof(((ecat_foe_core_t *)0)->residual_buf) == 512 ? 1 : -1];\n')
    subprocess.run([os.environ.get('CC', 'cc'), '-std=c99', '-I' + str(root / 'include'),
                    '-I' + str(tmp_path), '-DECAT_FOE_CONFIG_HEADER="ecat_foe_conf.h"',
                    '-c', str(source), '-o', str(tmp_path / 'check.o')], check=True)
    # Every TU must select the custom config even when the template is seen first.
    first = tmp_path / 'template_first.c'
    first.write_text('#include "ecat_foe_conf_template.h"\n'
                     '#include "ecat_foe_core.h"\n'
                     'typedef char check_size[sizeof(((ecat_foe_core_t *)0)->residual_buf) == 512 ? 1 : -1];\n')
    subprocess.run([os.environ.get('CC', 'cc'), '-std=c99', '-Wall', '-Werror',
                    '-I' + str(root / 'include'), '-I' + str(tmp_path),
                    '-DECAT_FOE_CONFIG_HEADER="ecat_foe_conf.h"', '-c', str(first),
                    '-o', str(tmp_path / 'template_first.o')], check=True)
    caller = tmp_path / 'caller.c'
    caller.write_text('#include "ecat_foe_core.h"\n'
                      'int port_get_version_floor(uint16_t id, uint32_t *v) { (void)id; (void)v; return 0; }\n'
                      'int main(void) { ecat_foe_core_t core; return ecat_foe_core_init(&core, 0); }\n')
    cc = os.environ.get('CC', 'cc')
    flags = [cc, '-std=c99', '-I' + str(root / 'include'), '-I' + str(tmp_path)]
    for name, source_path, extra in [
            ('caller', caller, []),
            ('core', root / 'src/ecat_foe_core.c', ['-DECAT_FOE_CONFIG_HEADER="ecat_foe_conf.h"']),
            ('efw', root / 'src/ecat_foe_efw.c', []),
            ('reg', root / 'src/ecat_target_registry.c', [])]:
        subprocess.run(flags + extra + ['-c', str(source_path), '-o', str(tmp_path / (name + '.o'))], check=True)
    mismatch = subprocess.run([cc, *(str(tmp_path / (name + '.o')) for name in ('caller', 'core', 'efw', 'reg')),
                               '-o', str(tmp_path / 'mismatch')], capture_output=True, text=True)
    assert mismatch.returncode != 0, 'mismatched core and caller configurations must fail to link'
    assert 'ecat_foe_config_abi_' in mismatch.stderr, mismatch.stderr
    subprocess.run(flags + ['-DECAT_FOE_CONFIG_HEADER="ecat_foe_conf.h"', '-c', str(caller),
                            '-o', str(tmp_path / 'custom_caller.o')], check=True)
    subprocess.run([cc, *(str(tmp_path / (name + '.o')) for name in ('custom_caller', 'core', 'efw', 'reg')),
                    '-o', str(tmp_path / 'matching')], check=True)
    # A caller compiled against the prior public-layout ABI must not link.
    old_include = tmp_path / 'old_include'
    shutil.copytree(root / 'include', old_include)
    old_abi = old_include / 'ecat_foe_config_abi.h'
    assert 'ecat_foe_config_abi_v3_h' in old_abi.read_text()
    old_abi.write_text(old_abi.read_text().replace('ecat_foe_config_abi_v3_h', 'ecat_foe_config_abi_v2_h'))
    subprocess.run([cc, '-std=c99', '-I' + str(old_include), '-I' + str(tmp_path),
                    '-DECAT_FOE_CONFIG_HEADER="ecat_foe_conf.h"', '-c', str(caller),
                    '-o', str(tmp_path / 'old_caller.o')], check=True)
    old_link = subprocess.run([cc, *(str(tmp_path / (name + '.o')) for name in ('old_caller', 'core', 'efw', 'reg')),
                               '-o', str(tmp_path / 'old_link')], capture_output=True, text=True)
    assert old_link.returncode != 0 and 'ecat_foe_config_abi_' in old_link.stderr, old_link.stderr
    # A TU need not call init: accessing the public layout must still carry the ABI reference.
    observer = tmp_path / 'observer.c'
    observer.write_text('#include "ecat_foe_core.h"\n'
                        'int observe(ecat_foe_core_t *core) { return (int)core->residual_len; }\n')
    subprocess.run(flags + ['-c', str(observer), '-o', str(tmp_path / 'observer.o')], check=True)
    mixed = subprocess.run([cc, *(str(tmp_path / (name + '.o')) for name in ('custom_caller', 'core', 'efw', 'reg', 'observer')),
                            '-o', str(tmp_path / 'mixed')], capture_output=True, text=True)
    assert mixed.returncode != 0 and 'ecat_foe_config_abi_' in mixed.stderr, mixed.stderr
    # Equivalent preprocessor expressions must link to the literal-built core.
    for unit in ('(512U)', '(256U * 2U)', '(1U << 9)', '0x200U'):
        expression_config = config.replace('ECAT_FOE_MAX_WRITE_UNIT             512U',
                                            'ECAT_FOE_MAX_WRITE_UNIT             ' + unit)
        expression_config = expression_config.replace('ECAT_FOE_HEADER_BUF_MAX             148U',
                                                       'ECAT_FOE_HEADER_BUF_MAX             (144U + 4U)')
        (tmp_path / 'ecat_foe_conf.h').write_text(expression_config)
        subprocess.run(flags + ['-DECAT_FOE_CONFIG_HEADER="ecat_foe_conf.h"', '-c', str(caller),
                                '-o', str(tmp_path / 'expression.o')], check=True)
        subprocess.run([cc, *(str(tmp_path / (name + '.o')) for name in ('expression', 'core', 'efw', 'reg')),
                        '-o', str(tmp_path / 'expression')], check=True)
    # Optimization and linker dead-stripping must preserve ABI symbol checks.
    import sys
    compile_strip = ['-ffunction-sections', '-fdata-sections'] if sys.platform != 'darwin' else []
    link_strip = ['-Wl,--gc-sections'] if sys.platform != 'darwin' else ['-Wl,-dead_strip']
    strip_flags = [cc, '-std=c99', '-O2', '-I' + str(root / 'include'), '-I' + str(tmp_path)] + compile_strip
    for name, source_path, extra in [
            ('strip_caller_mismatch', caller, []),
            ('strip_caller_match', caller, ['-DECAT_FOE_CONFIG_HEADER="ecat_foe_conf.h"']),
            ('strip_core', root / 'src/ecat_foe_core.c', ['-DECAT_FOE_CONFIG_HEADER="ecat_foe_conf.h"']),
            ('strip_efw', root / 'src/ecat_foe_efw.c', []),
            ('strip_reg', root / 'src/ecat_target_registry.c', [])]:
        subprocess.run(strip_flags + extra + ['-c', str(source_path), '-o', str(tmp_path / (name + '.o'))], check=True)
    strip_mismatch = subprocess.run(
        [cc, '-O2'] + link_strip +
        [str(tmp_path / (name + '.o')) for name in ('strip_caller_mismatch', 'strip_core', 'strip_efw', 'strip_reg')] +
        ['-o', str(tmp_path / 'strip_mismatch')],
        capture_output=True, text=True)
    assert strip_mismatch.returncode != 0, 'mismatched core configuration under dead-strip must fail to link'
    assert 'ecat_foe_config_abi_' in strip_mismatch.stderr, strip_mismatch.stderr
    subprocess.run(
        [cc, '-O2'] + link_strip +
        [str(tmp_path / (name + '.o')) for name in ('strip_caller_match', 'strip_core', 'strip_efw', 'strip_reg')] +
        ['-o', str(tmp_path / 'strip_match')],
        check=True)

    # Verify both ABI headers support ARMCC 5 (__CC_ARM), IAR, and GCC/Clang without dropping checks.
    for hdr_name in ('ecat_target_registry.h', 'ecat_foe_core.h'):
        hdr_text = (root / 'include' / hdr_name).read_text(encoding='utf-8')
        assert 'defined(__has_attribute)' in hdr_text, hdr_name
        assert 'defined(__CC_ARM)' in hdr_text, hdr_name
        assert '__attribute__((used))' in hdr_text, hdr_name
        assert 'diag_suppress 177' in hdr_text, hdr_name
        assert 'defined(__IAR_SYSTEMS_ICC__)' in hdr_text, hdr_name
        assert 'ECAT_DISABLE_ABI_CHECK' in hdr_text, hdr_name
print('PASS: custom core configuration controls public buffer size')
