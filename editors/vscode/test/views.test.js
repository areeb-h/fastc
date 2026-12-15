const test = require('node:test');
const assert = require('node:assert/strict');
const grammar = require('../syntaxes/fastc.tmLanguage.json');
test('view and client view declarations highlight', () => {
    const decl = grammar.repository.code.patterns.find(p => p.match && p.match.includes('(view)'));
    const re = new RegExp(decl.match);
    assert.equal(re.exec('view Counter(start: int) {')[3], 'view');
    assert.equal(re.exec('client view Clock() {')[2], 'client');
    assert.equal(re.exec('export view Page(title: str) {')[4], 'Page');
    assert.equal(re.test('view = 3'), false);
});
