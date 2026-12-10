const test = require('node:test');
const assert = require('node:assert/strict');
const grammar = require('../syntaxes/fastc.tmLanguage.json');
const snippets = require('../snippets/fastc.json');
const capabilities = require('../../../docs/capabilities-v1.json');
test('typed failure keywords are highlighted without matching prefixes', () => {
    const control = grammar.repository.code.patterns.find(p => p.name === 'keyword.control.fastc');
    const regex = new RegExp(control.match);
    for (const word of ['fail', 'fails']) assert.ok(regex.test(word));
    assert.equal(regex.test('failure'), false);
});
test('failure snippets and compiler capabilities agree', () => {
    assert.equal(snippets['Typed failure'].prefix, 'fail');
    assert.ok(snippets['Failing function'].body[0].includes(' fails '));
    assert.equal(capabilities.features.explicit_typed_fail, 'supported');
    assert.equal(capabilities.features.named_record_argument_shorthand, 'supported');
    assert.equal(capabilities.features.sc1_syntax_migration, 'in_progress');
});
