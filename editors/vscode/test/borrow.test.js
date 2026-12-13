const test = require('node:test');
const assert = require('node:assert/strict');
const grammar = require('../syntaxes/fastc.tmLanguage.json');
const capabilities = require('../../../docs/capabilities-v1.json');

test('borrow highlights only starting a parameter type and is experimental', () => {
    const rule = grammar.repository.code.patterns.find(p => p.match && p.match.includes('(borrow)'));
    const regex = new RegExp(rule.match);
    assert.equal(regex.exec('fn total(xs: borrow [int]) -> int {')[1], 'borrow');
    assert.equal(regex.exec('fn lookup(key: str, cache: borrow Cache) -> int {')[1], 'borrow');
    assert.equal(regex.exec('fn first[T](xs: borrow [T]) -> T? {')[1], 'borrow');
    assert.equal(regex.test('borrow = 3'), false);
    assert.equal(regex.test('print(borrow)'), false);
    assert.equal(regex.test('fn f(borrow: int) -> int {'), false);
    assert.equal(regex.test('total(xs: borrow)'), false);
    assert.equal(capabilities.features.borrow_parameters, 'experimental');
});
