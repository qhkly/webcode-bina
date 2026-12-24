import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';
import { open, execute, reserve } from './sqlite-mall.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const manifest = JSON.parse(readFileSync(join(here, '../agent-tasks/tasks.json'), 'utf8'));
const steps = manifest.host_tasks.find(t => t.id === 'native-mall').steps;
const appBina = resolve(process.env.BINA_CLI ?? join(here, '../../target/debug/bina'));
const declaration = join(here, '../order-system/mall.bapp');
const bina = resolve(process.env.BINA_MALL_HOST ?? join(here, '../../target/debug/examples/native_mall'));
function check(command, args, expected) {
    const r = spawnSync(command, args, { encoding: 'utf8', timeout: 15000 });
    assert.equal(r.status, 0, r.stderr);
    assert.deepEqual(JSON.parse(r.stdout), JSON.parse(expected));
}
test('same public CLI contract, separate fresh process per step', () => {
    const root = mkdtempSync(join(tmpdir(), 'mall-comparison-'));
    try {
        for (const step of steps) {
            const args = [step.action, ...step.args];
            check(bina, [join(root, 'bina'), ...args], step.expected);
            check(appBina, ['app', declaration, join(root, 'app'), ...args], step.expected);
            check(process.execPath, [join(here, 'sqlite-mall.mjs'), join(root, 'sqlite'), ...args], step.expected);
        }
        console.log(JSON.stringify({ completedPerImplementation: steps.length, implementations: 3 }));
    } finally { rmSync(root, { recursive: true, force: true }); }
});
test('SQLite late failure rolls back order and stock; verify durable exact unit relations', () => {
    const dir = mkdtempSync(join(tmpdir(), 'sqlite-mall-rollback-'));
    let db;
    try {
        db = open(dir);
        execute(db, ['init']);
        const snapshot = () => [
            db.prepare('SELECT * FROM stock ORDER BY id').all(),
            db.prepare('SELECT * FROM orders ORDER BY request').all(),
        ];
        const before = snapshot();
        assert.throws(() => reserve(db, 'tea', 'req-a', () => { throw Error('after create'); }), /after create/);
        assert.deepEqual(snapshot(), before);
        assert.throws(() => reserve(db, 'tea', 'tea'), /FOREIGN KEY/);
        assert.deepEqual(snapshot(), before);
        assert.equal(reserve(db, 'tea', 'req-a'), 'created');
        db.close(); db = open(dir);
        assert.equal(reserve(db, 'tea', 'req-a'), 'already-created');
        assert.equal(reserve(db, 'cup', 'req-a'), 'request-conflict');
        assert.equal(reserve(db, 'tea', 'req-b'), 'created');
        assert.equal(reserve(db, 'tea', 'req-c'), 'sold-out');
        assert.equal(reserve(db, 'cup', 'req-c'), 'created');
        db.close(); db = open(dir);
        const rows = db.prepare('SELECT o.*, s.product AS stock_product,s.status AS stock_status FROM orders o JOIN stock s ON s.id=o.unit').all();
        assert.equal(rows.length, 3);
        assert.equal(new Set(rows.map(r => r.unit)).size, 3);
        assert(rows.every(r => r.product === r.stock_product && r.stock_status === 'reserved'));
    } finally { db?.close(); rmSync(dir, { recursive: true, force: true }); }
});
