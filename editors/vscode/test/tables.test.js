const test = require('node:test');
const assert = require('node:assert/strict');
const grammar = require('../syntaxes/fastc.tmLanguage.json');
const capabilities = require('../../../docs/capabilities-v1.json');

// `table` records (ADR 0083 section 10): `table NAME` follows a record's
// fields like `sealed`; `table` is a name anywhere else.
test('table highlights after fields, is a name elsewhere, and is experimental', () => {
    const rule = grammar.repository.code.patterns.find(p => p.match && p.match.includes('(table)'));
    const regex = new RegExp(rule.match);
    const after = regex.exec('type Book(id: int, title: str) table books');
    assert.equal(after[1], 'table');
    assert.equal(after[2], 'books');
    assert.equal(regex.exec('type Note(id: int) sealed table notes')[1], 'table');
    assert.equal(regex.exec('    table rows')[2], 'rows');
    assert.equal(regex.test('table = 3'), false);
    assert.equal(regex.test('print(table)'), false);
    assert.equal(regex.test('type T(table: int)'), false);
    assert.equal(capabilities.features.sql_table_records, 'experimental');
});
