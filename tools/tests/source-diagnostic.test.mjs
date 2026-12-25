// SPDX-License-Identifier: LicenseRef-MITNC-1.0
import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const bina = join(root, 'target/debug/bina' + (process.platform === 'win32' ? '.exe' : ''));
const run = (...args) => {
    const result = spawnSync(bina, args, { cwd: root, encoding: 'utf8', timeout: 15000, shell: false });
    assert.ifError(result.error);
    assert.equal(result.signal, null);
    return result;
};
test('source diagnostics are opt-in JSON with accurate Unicode and legacy compatibility', () => {
    const temp = mkdtempSync(join(tmpdir(), 'bina-cli-diag-'));
    try {
        const path = join(temp, '测试.bina');
        const check = (source, phase, expectedText) => {
            writeFileSync(path, source);
            const old = run('check', path);
            const typed = run('check-json', path);
            assert.equal(typed.status, 1, typed.stderr);
            assert.equal(old.status, 1);
            const json = JSON.parse(typed.stdout);
            assert.equal(json.ok, false);
            assert.equal(json.file, path);
            assert.equal(json.diagnostics.length, 1);
            const diagnostic = json.diagnostics[0];
            assert.equal(diagnostic.severity, 'error');
            assert.equal(diagnostic.phase, phase);
            assert.equal(old.stderr.trim(), 'bina: ' + diagnostic.message);
            assert.equal(typed.stderr.trim(), old.stderr.trim());
            if (expectedText === null) assert.equal(diagnostic.span, null);
            else {
                const span = diagnostic.span;
                assert.equal(Buffer.from(source).subarray(span.start_byte, span.end_byte).toString(), expectedText);
            }
            return diagnostic.span;
        };
        assert.match(run('--help').stderr, /\bcheck-json\b/);
        const typed = check('fn main()->Int {\n    let n:Int=true;\n    n\n}', 'type', 'true');
        assert.deepEqual(typed, {start_byte:31,end_byte:35,start_line:2,start_column:15,end_line:2,end_column:19});
        check('fn main()->Int { let n:Int=; n }', 'syntax', ';');
        const unicode = 'fn main()->Int { let label:Bytes="茶😀"; @ }';
        const lexical = check(unicode, 'lexical', '@');
        assert.equal(lexical.start_byte, Buffer.byteLength(unicode.split('@')[0]));
        assert.equal(lexical.start_column, [...unicode.split('@')[0]].length+1);
        check('fn helper()->Int{42}', 'syntax', null);
        check('fn main()->Int{42\n', 'syntax', '');
        writeFileSync(path, 'fn main()->Int { 42 }');
        assert.equal(run('check', path).stdout.trim(), 'OK: Int');
        assert.equal(run('run', path).stdout.trim(), '42');
        const success = run('check-json', path);
        assert.equal(success.status, 0);
        assert.deepEqual(JSON.parse(success.stdout), {
            ok:true,file:path,result_type:'Int',unresolved_imports:0,diagnostics:[]
        });
        const host = run('check-json', join(root,'examples/order-system/reference-mall-reserve.bina'));
        assert.equal(host.status,0);
        assert.equal(JSON.parse(host.stdout).unresolved_imports,8);
        const missing = run('check-json', join(temp,'missing.bina'));
        assert.equal(missing.status,1);
        assert.equal(JSON.parse(missing.stdout).diagnostics[0].span,null);
    } finally {
        rmSync(temp,{recursive:true,force:true});
    }
});
