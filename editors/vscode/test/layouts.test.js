const test = require('node:test');
const assert = require('node:assert/strict');
const grammar = require('../syntaxes/fastc.tmLanguage.json');
const capabilities = require('../../../docs/capabilities-v1.json');

// Record layouts (ADR 0069): `layout(c)` and `layout(packed)` follow a
// record's fields like `sealed`; `layout` is a name anywhere else. The
// byte-order methods are ordinary method names.
test('layout highlights after fields, is a name elsewhere, and is experimental', () => {
    const rule = grammar.repository.code.patterns.find(p => p.match && p.match.includes('layout(?=\\()'));
    const regex = new RegExp(rule.match);
    assert.equal(regex.exec('type Header(magic: u32, size: u64) layout(packed)')[1], 'layout');
    assert.equal(regex.exec('export type Wire(a: byte) sealed layout(c)')[2], 'layout');
    assert.equal(regex.exec(') layout(packed)')[1], 'layout');
    assert.equal(regex.test('layout = 3'), false);
    assert.equal(regex.test('print(layout)'), false);
    assert.equal(regex.test('type T(a: int) layout'), false);
    for (const name of ['read_le', 'write_be', 'push_le']) {
        assert.equal(new RegExp(`\\b${name}\\b`).test(JSON.stringify(grammar)), false, `the grammar names ${name}`);
    }
    assert.equal(capabilities.features.record_layouts, 'experimental');
    assert.equal(capabilities.features.byte_order, 'experimental');
});
