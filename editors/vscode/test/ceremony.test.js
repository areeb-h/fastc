const test = require('node:test');
const assert = require('node:assert/strict');
const grammar = require('../syntaxes/fastc.tmLanguage.json');
const capabilities = require('../../../docs/capabilities-v1.json');
test('`with` highlights only before a parenthesis, and ADR 0055 is listed', () => {
    const w = grammar.repository.code.patterns.find(p => p.name === 'keyword.operator.with.fastc');
    assert.ok(new RegExp(w.match).test('t with (done: true)'));
    assert.equal(new RegExp(w.match).test('with = 1'), false);
    assert.equal(capabilities.features.defaults_and_named_arguments, 'experimental');
});
