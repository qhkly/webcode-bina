// SPDX-License-Identifier: LicenseRef-MITNC-1.0
// This tests isolated tooling, not the ability of an independent model.
import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const bina = join(root, 'target/debug/bina' + (process.platform === 'win32' ? '.exe' : ''));
const examples = join(root, 'target/debug/examples');
const run = (cwd, ...args) => {
    const result = spawnSync(process.execPath, args, { cwd, encoding: 'utf8', timeout: 30000, shell: false });
    assert.ifError(result.error);
    assert.equal(result.signal, null);
    return result;
};
test('cold bundle exercises real compiler and hosts, accepts valid variants, rejects bad candidate', () => {
    const temp = mkdtempSync(join(tmpdir(), 'bina-agent-cold-test-'));
    try {
        const bundle = join(temp, 'bundle');
        const exported = run(root, 'tools/agent-check.mjs', '--bundle', bundle);
        assert.equal(exported.status, 0, exported.stderr);
        assert.ok(existsSync(join(bundle, 'LICENSE')));
        assert.ok(!existsSync(join(bundle, '.git')));
        assert.ok(!existsSync(join(bundle, 'examples/agent-tasks/reference')));
        const candidates = join(temp, 'solutions');
        mkdirSync(candidates);
        // Alternative working implementations; no reference solutions used at runtime.
        writeFileSync(join(candidates, 'stock.bina'), 'fn solve(available:Int,requested:Int)->Bool { if requested<=0 {false} else {available>=requested} }');
        writeFileSync(join(candidates, 'shipping.bina'), 'fn solve(units:Int)->Int { let base:Int=units*6; if units>5 {base-(units-5)*2} else {base} }');
        writeFileSync(join(candidates, 'capacity.bina'), 'fn solve(required:Int)->Int { let start:Int=1; while p:Int=start;p<required {p+p} }');
        const argv = ['tools/agent-check.mjs', '--bina', bina, '--examples', examples, '--candidate', candidates];
        const report = join(temp, 'report.json');
        const result = run(bundle, ...argv, '--report', report);
        assert.equal(result.status, 0, result.stderr + result.stdout);
        const summary = JSON.parse(result.stdout);
        assert.equal(summary.failed, 0);
        assert.equal(summary.passed, 73);
        const detailed = JSON.parse(readFileSync(report, 'utf8'));
        assert.equal(detailed.rows.length, 73);
        assert.ok(detailed.rows.some(row => row.status !== 0 && row.pass && row.stderr));
        assert.ok(detailed.rows.every(row => Number.isFinite(row.durationMs)));
        writeFileSync(join(candidates, 'stock.bina'), 'fn solve(a:Int,b:Int)->Bool { true }');
        const invalid = run(bundle, ...argv);
        assert.equal(invalid.status, 1, invalid.stderr);
        assert.equal(JSON.parse(invalid.stdout).failed, 3);
    } finally {
        rmSync(temp, { recursive: true, force: true });
    }
});
