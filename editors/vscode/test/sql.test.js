const test = require('node:test');
const assert = require('node:assert/strict');
const grammar = require('../syntaxes/fastc.tmLanguage.json');
const capabilities = require('../../../docs/capabilities-v1.json');

// Oniguruma's lookbehind is close enough to JavaScript's for these cases.
test('sql blocks open as embedded SQL, except as a name in a head, and are experimental', () => {
    const block = grammar.repository.sql.patterns.find(p => p.begin.includes('(sql)'));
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

test('predicate bodies are embedded SQL and @{…} splices are Fastc', () => {
    const decl = grammar.repository.sql.patterns.find(p => p.begin.includes('(predicate)'));
    const begin = new RegExp(decl.begin);
    for (const ok of ['predicate cheap(max: int) {', 'export predicate p() {', '  predicate m(s: Search, f: fn(int) -> int) {']) {
        assert.ok(begin.test(ok), ok);
    }
    for (const no of ['x = predicate(a) {', 'predicates(x) {', 'fn predicate() {']) {
        assert.equal(begin.test(no), false, no);
    }
    const body = grammar.repository['sql-body'].patterns;
    const splice = body.find(p => p.name === 'meta.interpolation.splice.fastc');
    assert.equal(new RegExp(splice.begin).exec('WHERE @{matching(s, p)}')[2], 'matching');
    // `@{` is tried before a plain `{`, which would read SQL.
    assert.ok(body.indexOf(splice) < body.findIndex(p => p.begin === '\\{'));
    assert.equal(capabilities.features.sql_predicates, 'experimental');
});
