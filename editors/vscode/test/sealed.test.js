const test = require('node:test');
const assert = require('node:assert/strict');
const grammar = require('../syntaxes/fastc.tmLanguage.json');
const capabilities = require('../../../docs/capabilities-v1.json');
test('sealed, opaque, literal and without highlight after fields and are experimental', () => {
    const rule = grammar.repository.code.patterns.find(p => p.match && p.match.includes('(sealed|opaque|literal|without'));
    const regex = new RegExp(rule.match);
    const both = regex.exec('export type Key(bytes: [byte]) sealed opaque json(case: camel)');
    assert.deepEqual([both[1], both[2]], ['sealed', 'opaque']);
    assert.equal(regex.exec('    opaque')[1], 'opaque');
    assert.equal(regex.test('sealed = true'), false);
    assert.equal(regex.test('print(sealed)'), false);
    assert.equal(regex.exec('type Secret[T](value: T) opaque without(Data, Eq)')[2], 'without');
    assert.equal(regex.test('print(x) without'), false);
    assert.equal(regex.exec('export type Sql(text: str) sealed opaque literal')[1], 'sealed');
    assert.equal(capabilities.features.literal_types, 'experimental');
    assert.equal(capabilities.features.sealed_and_opaque, 'experimental');
    assert.equal(capabilities.features.without_constraints, 'experimental');
});
