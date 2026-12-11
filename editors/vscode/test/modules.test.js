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
test('extern blocks highlight and have a snippet', () => {
    const declarations = grammar.repository.code.patterns.find(p => p.match && p.match.includes('extern'));
    const types = grammar.repository.code.patterns.find(p => p.match && p.match.includes('cstr'));
    for (const word of ['extern', 'link']) assert.ok(new RegExp(declarations.match).test(word));
    for (const word of ['cstr', 'c_int', 'size_t', 'c_double']) assert.ok(new RegExp(types.match).test(word));
    assert.ok(snippets['C functions'].body[0].startsWith('extern "'));
    assert.equal(capabilities.features.c_interop, 'in_progress');
});
