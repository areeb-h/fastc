const test = require('node:test');
const assert = require('node:assert/strict');
const grammar = require('../syntaxes/fastc.tmLanguage.json');
const capabilities = require('../../../docs/capabilities-v1.json');

// Oniguruma's lookbehind is close enough to JavaScript's for these cases.
test('sql blocks open as embedded SQL, except as a name in a head, and are experimental', () => {
    const block = grammar.repository.sql.patterns[0];
    const begin = new RegExp(block.begin);
    for (const ok of ['q = sql { SELECT 1 }', 'one(db, sql {', 'sql main {']) {
        assert.ok(begin.test(ok), ok);
    }
    for (const name of ['if sql {', 'while sql {', 'match sql {', 'for x in sql {', 'catch sql {', 'mysql {']) {
        assert.equal(begin.test(name), false, name);
    }
    const body = grammar.repository['sql-body'].patterns;
    const bound = new RegExp(body.find(p => p.name === 'variable.other.bound.fastc').match);
    assert.equal(bound.exec('WHERE id = $input.title AND')[0], '$input.title');
    assert.ok(body.some(p => p.name === 'meta.interpolation.fastc' && p.begin === '\\$\\('));
    assert.ok(grammar.patterns.findIndex(p => p.include === '#sql') < grammar.patterns.findIndex(p => p.include === '#code'));
    assert.equal(capabilities.features.sql_blocks, 'experimental');
});
