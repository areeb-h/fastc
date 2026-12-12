const test = require('node:test');
const assert = require('node:assert/strict');
const grammar = require('../syntaxes/fastc.tmLanguage.json');
const capabilities = require('../../../docs/capabilities-v1.json');
test('`interface` highlights only before a name, and ADR 0058 is listed', () => {
    const i = grammar.repository.code.patterns.find(p => p.captures && p.captures['1'] && p.captures['1'].name === 'keyword.declaration.interface.fastc');
    assert.ok(new RegExp(i.match).test('interface Shape {'));
    assert.equal(new RegExp(i.match).test('interface = 1'), false);
    for (const f of ['generic_functions', 'generic_types', 'interfaces', 'shared_function_names']) {
        assert.equal(capabilities.features[f], 'experimental');
    }
});
