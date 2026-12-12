const test = require('node:test');
const assert = require('node:assert/strict');
const grammar = require('../syntaxes/fastc.tmLanguage.json');
const capabilities = require('../../../docs/capabilities-v1.json');
test('sealed and opaque highlight after fields and are experimental', () => {
    const rule = grammar.repository.code.patterns.find(p => p.match && p.match.includes('(sealed|opaque)'));
    const regex = new RegExp(rule.match);
    const both = regex.exec('export type Key(bytes: [byte]) sealed opaque json(case: camel)');
    assert.deepEqual([both[1], both[2]], ['sealed', 'opaque']);
    assert.equal(regex.exec('    opaque')[1], 'opaque');
    assert.equal(regex.test('sealed = true'), false);
    assert.equal(regex.test('print(sealed)'), false);
    assert.equal(capabilities.features.sealed_and_opaque, 'experimental');
});
