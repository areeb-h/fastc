const test = require('node:test');
const assert = require('node:assert/strict');
const grammar = require('../syntaxes/fastc.tmLanguage.json');
const snippets = require('../snippets/fastc.json');
const capabilities = require('../../../docs/capabilities-v1.json');
test('tests and assert highlight, have snippets and are Preview', () => {
    const control = grammar.repository.code.patterns.find(p => p.name === 'keyword.control.fastc' && p.match.includes('continue'));
    assert.ok(new RegExp(control.match).test('assert'));
    const decl = grammar.repository.code.patterns.find(p => p.match && p.match.includes('(panics)'));
    const regex = new RegExp(decl.match);
    assert.equal(regex.exec('test "adds" {')[1], 'test');
    assert.equal(new RegExp(decl.match, 'g').exec('test "x" panics "boom" {') !== null, true);
    assert.equal(regex.test('test = 1'), false);
    assert.ok(snippets['Test'].body[0].startsWith('test "'));
    assert.ok(snippets['Test that panics'].body[0].includes(' panics "'));
    assert.equal(capabilities.commands.test.status, 'supported');
    assert.equal(capabilities.features.tests_and_assert, 'supported');
});
test('v0.2.6 snippets: SQL query, transaction, UUID key and command-line options', () => {
    assert.ok(snippets['SQL query'].body[0].includes('sql { SELECT'));
    assert.ok(snippets['Transaction block'].body[0].startsWith('transaction '));
    assert.ok(snippets['UUID key'].body[0].includes('std.uuid'));
    assert.ok(snippets['Command-line options'].body.join('\n').includes('options()?'));
});
test('v0.2.7 snippets: elapsed time on the monotonic clock', () => {
    const body = snippets['Measure elapsed time'].body.join('\n');
    assert.ok(body.includes('std.time') && body.includes('monotonic()') && body.includes('elapsed(start)'));
});
test('property tests: the test keyword before parameters, a snippet, experimental', () => {
    const decl = grammar.repository.code.patterns.find(p => p.match && p.match.includes('(panics)'));
    assert.equal(new RegExp(decl.match).exec('test "reverses" (xs: [int]) {')[1], 'test');
    assert.ok(snippets['Property test'].body[0].includes('" (${2:xs}: ${3:[int]}) {'));
    assert.equal(capabilities.features.property_tests, 'experimental');
});
