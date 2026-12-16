const test = require('node:test');
const assert = require('node:assert/strict');
const grammar = require('../syntaxes/fastc.tmLanguage.json');
const capabilities = require('../../../docs/capabilities-v1.json');

test('transaction highlights only in a transaction block and is experimental', () => {
    const rule = grammar.repository.code.patterns.find(p => p.match && p.match.includes('(transaction)'));
    const regex = new RegExp(rule.match);
    let m = regex.exec('    transaction db as tx {');
    assert.deepEqual([m[1], m[2], m[3]], ['transaction', undefined, 'as']);
    m = regex.exec('n = transaction read app.db as tx { 2 }');
    assert.deepEqual([m[1], m[2], m[3]], ['transaction', 'read', 'as']);
    m = regex.exec('transaction serializable db as tx{');
    assert.equal(m[2], 'serializable');
    m = regex.exec('transaction snapshot db as tx {');
    assert.equal(m[2], 'snapshot');
    m = regex.exec('transaction read serializable db as tx {');
    assert.equal(m[2], 'read serializable');
    // `serializable` here is the handle of a `read` block.
    m = regex.exec('transaction read serializable as tx {');
    assert.equal(m[2], 'read');
    // A handle named `read` is not a mode.
    m = regex.exec('transaction read as tx {');
    assert.deepEqual([m[1], m[2], m[3]], ['transaction', undefined, 'as']);
    // Limits after the handle's name (ADR 0084 PG3c).
    m = regex.exec('transaction db as tx lock_timeout 2s statement_timeout 500ms {');
    assert.deepEqual([m[1], m[2], m[3]], ['transaction', undefined, 'as']);
    assert.equal(regex.test('transaction db as tx lock_timeout x {'), false);
    assert.equal(regex.test('transaction(db, tx => 1)'), false);
    assert.equal(regex.test('transaction = 3'), false);
    assert.equal(regex.test('transaction db tx {'), false);
    assert.equal(capabilities.features.sql_transactions, 'experimental');
});
