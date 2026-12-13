const test = require('node:test');
const assert = require('node:assert/strict');
const grammar = require('../syntaxes/fastc.tmLanguage.json');
const capabilities = require('../../../docs/capabilities-v1.json');

test('region highlights only starting a region statement and is experimental', () => {
    const rule = grammar.repository.code.patterns.find(p => p.match && p.match.includes('(region)'));
    const regex = new RegExp(rule.match);
    assert.equal(regex.exec('    region request {')[1], 'region');
    assert.equal(regex.exec('region scratch{')[1], 'region');
    assert.equal(regex.test('region = 3'), false);
    assert.equal(regex.test('print(region)'), false);
    assert.equal(regex.test('fn region(n: int) -> int {'), false);
    assert.equal(regex.test('    region {'), false);
    assert.equal(capabilities.features.regions, 'experimental');
});
