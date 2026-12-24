#!/usr/bin/env node
// SPDX-License-Identifier: LicenseRef-MITNC-1.0
// Verify a trusted local candidate against the public profile and tasks.
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const manifest = JSON.parse(readFileSync(join(root, 'examples/agent-tasks/tasks.json'), 'utf8'));
const profile = JSON.parse(readFileSync(join(root, 'docs/agent-profile.json'), 'utf8'));
const args = process.argv.slice(2);
const options = new Map();
while (args.length) {
    const argument = args.shift();
    if (!['--bina', '--examples', '--candidate', '--bundle', '--report'].includes(argument)
        || !args.length || options.has(argument)) throw Error('usage: agent-check.mjs [--bina PATH] [--examples DIR] [--candidate DIR] [--bundle NEW_DIR] [--report NEW_FILE]');
    options.set(argument, resolve(args.shift()));
}
const bundleFiles = ['LICENSE', 'docs/AGENT-QUICKSTART.md', 'docs/agent-profile.json',
    'docs/SOURCE-DIAGNOSTICS.md', 'docs/NATIVE-MALL.md', 'examples/agent-tasks/tasks.json', 'tools/agent-check.mjs'];
if (options.has('--bundle')) {
    if (options.size !== 1) throw Error('--bundle must be used alone');
    const target = options.get('--bundle');
    if (existsSync(target)) throw Error('bundle destination already exists');
    mkdirSync(target);
    for (const path of bundleFiles) {
        mkdirSync(dirname(join(target, path)), { recursive: true });
        cpSync(join(root, path), join(target, path));
    }
    console.log('bundle created without reference solutions or repository history');
    process.exit(0);
}
const suffix = process.platform === 'win32' ? '.exe' : '';
const bina = options.get('--bina') ?? join(root, 'target/debug/bina' + suffix);
const examples = options.get('--examples') ?? join(root, 'target/debug/examples');
const candidates = options.get('--candidate') ?? join(root, 'examples/agent-tasks/reference');
const scratch = mkdtempSync(join(tmpdir(), 'bina-agent-check-'));
const rows = [];
const run = (program, argv) => {
    const started = performance.now();
    const child = spawnSync(program, argv, {
        cwd: scratch, encoding: 'utf8', timeout: 15000, maxBuffer: 1024 * 1024, shell: false
    });
    if (child.error || child.signal || child.status === null)
        throw Error('execution infrastructure failure: ' + (child.error?.message ?? child.signal));
    return { status: child.status, stdout: child.stdout.trim(), stderr: child.stderr.trim(), durationMs: Math.round(performance.now() - started) };
};
const check = (id, actual, expected, fail = false) => {
    const pass = fail ? actual.status !== 0 && actual.stderr.length > 0 :
        actual.status === 0 && actual.stdout === expected;
    rows.push({ id, pass, expected: fail ? 'nonzero exit and stderr' : expected, ...actual });
};
const safeId = id => {
    if (!/^[a-z][a-z0-9-]*$/.test(id)) throw Error('invalid task ID');
    return id;
};
try {
    for (const example of profile.feedback) {
        const id = safeId(example.name);
        const path = join(scratch, 'feedback-' + id + '.bina');
        writeFileSync(path, example.source + '\n');
        check('profile/' + id + '/check', run(bina, ['check', path]),
            example.check_stdout, example.check_fails === true);
        if (example.run_stdout !== undefined || example.run_fails) {
            check('profile/' + id + '/run', run(bina, ['run', path]),
                example.run_stdout, example.run_fails === true);
        }
    }
    // Every Bina example in the guide must still work as documented.
    const guide = readFileSync(join(root, 'docs/AGENT-QUICKSTART.md'), 'utf8');
    const snippets = [...guide.matchAll(/^```bina\r?\n([\s\S]*?)^```\s*$/gm)];
    if (snippets.length !== profile.guide_examples.length) throw Error('guide example count changed');
    for (const [index, example] of profile.guide_examples.entries()) {
        const id = safeId(example.name);
        const path = join(scratch, 'guide-' + id + '.bina');
        writeFileSync(path, snippets[index][1]);
        check('guide/' + id + '/check', run(bina, ['check', path]), example.check_stdout);
        check('guide/' + id + '/run', run(bina, ['run', path]), example.run_stdout, example.run_fails === true);
    }
    for (const task of manifest.tasks) {
        const id = safeId(task.id);
        const source = readFileSync(join(candidates, id + '.bina'), 'utf8');
        if (!['Int', 'Bool'].includes(task.returns)) throw Error('invalid result type');
        for (const [index, test] of task.cases.entries()) {
            if (test.args.length !== task.parameters.length || test.args.some((value, i) =>
                task.parameters[i] === 'Int' ? !Number.isSafeInteger(value)
                : task.parameters[i] !== 'Bool' || typeof value !== 'boolean')) throw Error('invalid test argument');
            const path = join(scratch, id + '-' + index + '.bina');
            writeFileSync(path, source + '\nfn main()->' + task.returns + '{solve(' + test.args.join(',') + ')}\n');
            const name = 'candidate/' + id + '/' + index;
            check(name + '/check', run(bina, ['check', path]), 'OK: ' + task.returns);
            if (rows.at(-1).pass) check(name + '/run', run(bina, ['run', path]), test.expected);
        }
    }
    for (const task of manifest.host_tasks) {
        const id = safeId(task.id);
        if (!['order_persistence', 'order_relationships', 'native_mall'].includes(task.binary)) throw Error('invalid fixture executable');
        const store = join(scratch, id);
        for (const [index, step] of task.steps.entries()) {
            const path = join(examples, task.binary + suffix);
            const extra = step.args ?? [];
            if (!Array.isArray(extra) || extra.some(value => typeof value !== 'string')) throw Error('invalid host arguments');
            check('host/' + id + '/' + index + '/' + step.action, run(path, [store, step.action, ...extra]), step.expected);
        }
    }
} finally {
    rmSync(scratch, { recursive: true, force: true });
}
const failed = rows.filter(row => !row.pass);
const summary = { profile: profile.profile, version: profile.profile_version,
    scope: options.has('--candidate') ? 'candidate' : 'reference', checks: rows.length,
    passed: rows.length - failed.length, failed: failed.length, failures: failed };
if (options.has('--report')) {
    writeFileSync(options.get('--report'), JSON.stringify({ ...summary, rows }, null, 2) + '\n', { flag: 'wx' });
}
console.log(JSON.stringify(summary, null, 2));
if (failed.length) process.exitCode = 1;
