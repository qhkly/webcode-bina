import test from 'node:test';
import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { promisify } from 'node:util';
import { mkdtemp, mkdir, readFile, writeFile, readdir, rm, rename } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createConnection } from 'node:net';

const exec = promisify(execFile);
const root = fileURLToPath(new URL('../../', import.meta.url));
const target = resolve(root, 'target/debug');
const bina = join(target, 'bina');
const mall = join(target, 'examples/mall_checkout');
const run = async (file, args) => exec(file, args, { cwd: root, timeout: 120_000 });
const sleep = async (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const header = Buffer.from('POST /checkout HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/octet-stream\r\nContent-Length: 8\r\n\r\n');

const request = async (port, data, split = 0) => new Promise((resolve, reject) => {
    const socket = createConnection({ host: '127.0.0.1', port });
    const chunks = [];
    socket.setTimeout(6_000);
    socket.on('timeout', () => socket.destroy(new Error('request timeout')));
    socket.on('error', reject);
    socket.on('data', (chunk) => chunks.push(chunk));
    socket.on('end', () => resolve(Buffer.concat(chunks)));
    socket.once('connect', async () => {
        try {
            if (split) {
                socket.write(data.subarray(0, split));
                await sleep(80);
                assert.equal(chunks.length, 0, 'reply before complete request');
                socket.write(data.subarray(split));
            } else {
                socket.write(data);
            }
        } catch (error) {
            socket.destroy(error);
        }
    });
});

const checkout = async (port, event, id, value = 0, fragment = false) => {
    const body = Buffer.alloc(8);
    body[0] = 1;
    body[1] = event;
    body.writeUInt32BE(id, 2);
    body.writeUInt16BE(value, 6);
    const reply = await request(port, Buffer.concat([header, body]), fragment ? header.length + 3 : 0);
    assert.match(reply.toString('ascii', 0, 15), /^HTTP\/1\.0 200 OK/);
    const row = reply.subarray(reply.indexOf('\r\n\r\n') + 4);
    assert.equal(row.length, 13);
    assert.equal(row[0], 1);
    assert.equal(row.readUInt32BE(9), id);
    assert.equal(row.readUInt16BE(5), 1999);
    return [row[1], row[2], row[3], row[4], row.readUInt16BE(7)];
};

const start = async (artifacts, data) => {
    const child = spawn(mall, ['--compiled', artifacts, data, 'serve', '0'], {
        cwd: root,
        stdio: ['ignore', 'pipe', 'pipe'],
    });
    let stderr = '';
    child.stderr.on('data', (chunk) => { stderr += chunk; });
    const done = new Promise((resolve) => child.once('close', resolve));
    const stop = async () => {
        child.kill();
        await done;
    };
    try {
        const port = await new Promise((resolve, reject) => {
            let output = '';
            const timer = setTimeout(() => reject(new Error('server startup timeout')), 8_000);
            const fail = (error) => { clearTimeout(timer); reject(error); };
            child.once('error', fail);
            child.once('exit', (code) => fail(new Error('server exited ' + code + ': ' + stderr)));
            child.stdout.on('data', (chunk) => {
                output += chunk;
                const match = output.match(/http:\/\/127\.0\.0\.1:(\d+)\//);
                if (match) { clearTimeout(timer); resolve(Number(match[1])); }
            });
        });
        return { port, stop };
    } catch (error) {
        await stop();
        throw error;
    }
};

test('third-generation Bina compiler builds and runs the persisted local mall', { timeout: 180_000 }, async () => {
    const dir = await mkdtemp(join(tmpdir(), 'bina-selfhost-mall-'));
    let server;
    try {
        await run('cargo', ['build', '--locked', '-p', 'binary-grammar-exp', '--bin', 'bina', '--example', 'mall_checkout']);
        const sources = join(root, 'examples/bootstrap');
        let compiler = join(dir, 'stage-0');
        await run(bina, ['bootstrap-seed', sources, compiler]);
        for (let generation = 1; generation <= 3; generation++) {
            const next = join(dir, 'stage-' + generation);
            await run(bina, ['bootstrap-rebuild', sources, compiler, next]);
            assert.equal(await readFile(join(next, 'bina.lock'), 'utf8'), await readFile(join(compiler, 'bina.lock'), 'utf8'));
            await rm(compiler, { recursive: true });
            compiler = next;
        }
        const artifacts = join(dir, 'artifacts');
        const data = join(dir, 'data');
        await mkdir(artifacts);
        await mkdir(data);
        for (const [source, file] of [
            ['examples/order-system/order.bina', 'order.bpk'],
            ['examples/mall/http.bina', 'http.bpk'],
            ['examples/mall/session.bina', 'session.bpk'],
        ]) {
            await run(bina, ['package-compile-direct', join(compiler, 'cache'), join(compiler, 'bina.lock'),
                'app', join(root, source), join(artifacts, file)]);
            console.log('Bina-produced', file, (await readFile(join(artifacts, file))).length, 'bytes');
        }
        // Runtime must not need the compiler store or editable source graphs.
        await rm(compiler, { recursive: true });
        server = await start(artifacts, data);
        const home = await request(server.port, Buffer.from('GET / HTTP/1.1\r\nHost: localhost\r\n\r\n'));
        assert.match(home.toString('utf8'), /HTTP\/1\.0 200 OK/);
        assert.ok(home.includes(Buffer.from('<html')));
        assert.deepEqual(await checkout(server.port, 1, 1, 3, true), [0, 1, 7, 3, 5997]);
        assert.deepEqual(await checkout(server.port, 1, 1, 3), [1, 1, 7, 3, 5997]);
        assert.deepEqual(await checkout(server.port, 2, 1, 5996), [7, 1, 7, 3, 5997]);
        assert.deepEqual(await checkout(server.port, 2, 1, 5997), [0, 2, 7, 3, 5997]);
        assert.deepEqual(await checkout(server.port, 4, 1), [0, 4, 7, 3, 5997]);
        assert.deepEqual(await checkout(server.port, 1, 2, 7), [0, 1, 0, 7, 13993]);
        assert.deepEqual(await checkout(server.port, 1, 3, 1), [4, 0, 0, 0, 0]);
        const malformed = await request(server.port, Buffer.concat([header, Buffer.from([2, 1, 0, 0, 0, 4, 0, 1])]));
        assert.match(malformed.toString('ascii'), /^HTTP\/1\.0 400 /);
        await server.stop();
        server = undefined;
        server = await start(artifacts, data);
        assert.deepEqual(await checkout(server.port, 0, 1), [0, 4, 0, 3, 5997]);
        assert.deepEqual(await checkout(server.port, 3, 2), [0, 3, 7, 7, 13993]);
        assert.deepEqual(await checkout(server.port, 3, 2), [1, 3, 7, 7, 13993]);
        assert.deepEqual(await checkout(server.port, 0, 4), [0, 0, 7, 0, 0]);
        await server.stop();
        server = undefined;
        const get = async () => JSON.parse((await run(mall, ['--compiled', artifacts, data, 'get', '1'])).stdout);
        const before = await get();
        assert.equal(before.state, 4);
        assert.equal(before.stock, 7);
        assert.equal(before.total, 5997);
        assert.deepEqual(await readdir(data), ['orders']);
        const rule = join(artifacts, 'order.bpk');
        await rename(rule, rule + '.saved');
        await assert.rejects(run(mall, ['--compiled', artifacts, data, 'get', '1']));
        await writeFile(rule, Buffer.from('invalid checked package'));
        await assert.rejects(run(mall, ['--compiled', artifacts, data, 'get', '1']));
        await rename(rule + '.saved', rule);
        assert.deepEqual(await get(), before);
        console.log('Self-hosted checkout: paid/shipped 5997 cents; duplicate/restart/stock/cancel and malformed requests verified; no source graph or compiler cache.');
    } finally {
        if (server) await server.stop();
        await rm(dir, { recursive: true, force: true });
    }
});
