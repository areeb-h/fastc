const test = require('node:test');
const assert = require('node:assert/strict');
const grammar = require('../syntaxes/fastc.tmLanguage.json');
const snippets = require('../snippets/fastc.json');
const capabilities = require('../../../docs/capabilities-v1.json');
test('module keywords, snippets and compiler capabilities agree', () => {
    const declarations = grammar.repository.code.patterns.find(p => p.match && p.match.includes('export|import'));
    const regex = new RegExp(declarations.match);
    for (const word of ['import', 'export']) assert.ok(regex.test(word));
    assert.equal(regex.test('imports'), false);
    assert.equal(snippets['Import'].prefix, 'import');
    assert.ok(snippets['Exported function'].body[0].startsWith('export fn '));
    assert.equal(capabilities.features.local_modules, 'supported');
    assert.equal(capabilities.commands['check-modules'].status, 'experimental');
});
