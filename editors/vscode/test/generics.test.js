const test = require('node:test');
const assert = require('node:assert/strict');
const grammar = require('../syntaxes/fastc.tmLanguage.json');
const capabilities = require('../../../docs/capabilities-v1.json');
test('`interface` highlights only before a name, and ADR 0058 is Preview (ADR 0119)', () => {
    const i = grammar.repository.code.patterns.find(p => p.captures && p.captures['1'] && p.captures['1'].name === 'keyword.declaration.interface.fastc');
    assert.ok(new RegExp(i.match).test('interface Shape {'));
    assert.equal(new RegExp(i.match).test('interface = 1'), false);
    for (const f of ['generic_functions', 'generic_types', 'interfaces', 'error_set_parameters', 'function_values', 'failing_function_values']) {
        assert.equal(capabilities.features[f], 'supported');
    }
    assert.equal(capabilities.features.shared_function_names, 'supported');
});
test('a call with type arguments highlights its name, and ADR 0058 lists them', () => {
    const p = grammar.repository.code.patterns.find(x => x.name === 'entity.name.function.fastc');
    const call = new RegExp(p.match);
    assert.equal('all[Book](db, q)'.match(call)[0], 'all');
    assert.equal('db.one[int](q)'.match(call)[0], 'one');
    assert.equal(call.test('xs[0] + 1'), false);
    const member = grammar.repository.code.patterns.find(x => x.name === 'variable.other.member.fastc');
    assert.equal(new RegExp(member.match).test('db.one[int](q)'), false);
    assert.equal(capabilities.features.explicit_type_arguments, 'supported');
});
