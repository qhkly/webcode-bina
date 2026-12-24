// Same fictional fixture and terminal contract as native_mall; Node >= 22.13.
import { DatabaseSync } from 'node:sqlite';
import { mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

// Persistence / schema and fixture.
export function open(dir) {
    mkdirSync(dir, { recursive: true });
    const db = new DatabaseSync(join(dir, 'mall.sqlite'));
    db.exec('PRAGMA foreign_keys=ON');
    return db;
}
export function initialize(db) {
    db.exec(`BEGIN;
        CREATE TABLE product(id TEXT PRIMARY KEY);
        CREATE TABLE request(id TEXT PRIMARY KEY);
        CREATE TABLE stock(id TEXT PRIMARY KEY, product TEXT NOT NULL REFERENCES product(id),
            status TEXT NOT NULL CHECK(status IN ('available','reserved')), UNIQUE(id,product));
        CREATE TABLE orders(request TEXT PRIMARY KEY REFERENCES request(id),
            product TEXT NOT NULL REFERENCES product(id), unit TEXT NOT NULL UNIQUE,
            status TEXT NOT NULL CHECK(status='open'),
            FOREIGN KEY(unit,product) REFERENCES stock(id,product));
        INSERT INTO product VALUES ('tea'),('cup');
        INSERT INTO request VALUES ('req-a'),('req-b'),('req-c'),('req-d');
        INSERT INTO stock VALUES ('tea-1','tea','available'),('tea-2','tea','available'),('cup-1','cup','available');
        COMMIT;`);
}
function transaction(db, work) {
    db.exec('BEGIN IMMEDIATE');
    try {
        const result = work();
        db.exec('COMMIT');
        return result;
    } catch (err) {
        db.exec('ROLLBACK');
        throw err;
    }
}

// Persistence / row mapping: each operation corresponds to one explicit SQL statement.
const previous = (db, request) => db.prepare('SELECT product,unit FROM orders WHERE request=?').get(request);
const available = (db, product) => db.prepare("SELECT id FROM stock WHERE product=? AND status='available' ORDER BY id LIMIT 1").get(product);
const markReserved = (db, id) => db.prepare("UPDATE stock SET status='reserved' WHERE id=? AND status='available'").run(id).changes;
const insertOrder = (db, request, product, unit) => db.prepare("INSERT INTO orders VALUES (?,?,?,'open')").run(request, product, unit);
const stockCount = (db, product) => db.prepare("SELECT count(*) AS n FROM stock WHERE product=? AND status='available'").get(product).n;
const orderCount = db => db.prepare("SELECT count(*) AS n FROM orders WHERE status='open'").get().n;

// Business policy (no SQL here). afterCreate is a test-only fault injection callback.
export function reserve(db, product, request, afterCreate = () => {}) {
    return transaction(db, () => {
        const old = previous(db, request);
        if (old) return old.product === product ? 'already-created' : 'request-conflict';
        const unit = available(db, product);
        if (!unit) return 'sold-out';
        if (markReserved(db, unit.id) !== 1) throw Error('stock update rejected');
        insertOrder(db, request, product, unit.id);
        afterCreate();
        return 'created';
    });
}

// Host / CLI validation and JSON result mapping.
function checkProduct(name) {
    if (!['tea', 'cup'].includes(name)) throw Error('unknown fixture product');
    return name;
}
function checkRequest(name) {
    if (!['req-a', 'req-b', 'req-c', 'req-d'].includes(name)) throw Error('unknown fixture request');
    return name;
}
export function execute(db, args) {
    if (args.length === 1 && args[0] === 'init') {
        initialize(db);
        return { result: 'initialized' };
    }
    if (args.length === 1 && args[0] === 'orders') return { orders: orderCount(db) };
    if (args.length === 2 && args[0] === 'stock') return { stock: stockCount(db, checkProduct(args[1])) };
    if (args.length === 3 && args[0] === 'reserve') return { result: reserve(db, checkProduct(args[1]), checkRequest(args[2])) };
    throw Error('expected init | stock <tea|cup> | orders | reserve <tea|cup> <req-a|req-b|req-c|req-d>');
}
if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
    let db;
    try {
        const [dir, ...args] = process.argv.slice(2);
        if (!dir) throw Error('usage: sqlite-mall.mjs <store-directory> <action> [args]');
        db = open(dir);
        console.log(JSON.stringify(execute(db, args)));
    } catch (err) {
        console.error('sqlite-mall:', err.message);
        process.exitCode = 1;
    } finally {
        db?.close();
    }
}
