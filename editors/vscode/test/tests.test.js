const test = require('node:test');
const assert = require('node:assert/strict');
const grammar = require('../syntaxes/fastc.tmLanguage.json');
const snippets = require('../snippets/fastc.json');
const capabilities = require('../../../docs/capabilities-v1.json');
test('tests and assert highlight, have snippets and are experimental', () => {
    const control = grammar.repository.code.patterns.find(p => p.name === 'keyword.control.fastc' && p.match.includes('continue'));
    assert.ok(new RegExp(control.match).test('assert'));
    const decl = grammar.repository.code.patterns.find(p => p.match && p.match.includes('(panics)'));
    const regex = new RegExp(decl.match);
    assert.equal(regex.exec('test "adds" {')[1], 'test');
    assert.equal(new RegExp(decl.match, 'g').exec('test "x" panics "boom" {') !== null, true);
    assert.equal(regex.test('test = 1'), false);
    assert.ok(snippets['Test'].body[0].startsWith('test "'));
    assert.ok(snippets['Test that panics'].body[0].includes(' panics "'));
    assert.equal(capabilities.commands.test.status, 'experimental');
    assert.equal(capabilities.features.tests_and_assert, 'experimental');
});
