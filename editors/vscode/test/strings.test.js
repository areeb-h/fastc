const test = require('node:test');
const assert = require('node:assert/strict');
const grammar = require('../syntaxes/fastc.tmLanguage.json');

// The double-quoted string rule follows the lexer (crates/syntax/src/lexer.rs):
// `{{` and `}}` are literal braces, only \n \t \r \0 \\ \" are escapes, a single
// `{` opens an interpolation and a lone `}` is an error. A string ends at its line.
const str = grammar.repository.strings.patterns.find(p => p.name === 'string.quoted.double.fastc');
const byName = name => str.patterns.find(p => p.name === name);

test('doubled braces are literal braces, not an interpolation', () => {
    const brace = new RegExp(byName('constant.character.escape.brace.fastc').match);
    assert.equal(brace.exec('fn main() {{ print(1) }}')[0], '{{');
    assert.equal(brace.exec(') }}')[0], '}}');
    const order = str.patterns.map(p => p.name);
    assert.ok(order.indexOf('constant.character.escape.brace.fastc') < order.indexOf('meta.interpolation.fastc'),
        '`{{` must be tried before the interpolation rule');
});

test('only the escapes the lexer knows are escapes', () => {
    const ok = new RegExp('^(?:' + byName('constant.character.escape.fastc').match + ')$');
    for (const e of ['\\n', '\\t', '\\r', '\\0', '\\\\', '\\"']) assert.ok(ok.test(e), e);
    for (const e of ['\\q', '\\{', '\\x41']) assert.equal(ok.test(e), false, e);
    assert.ok(byName('invalid.illegal.escape.fastc'));
});

test('an interpolation opens at a single brace and nested braces close inside it', () => {
    const hole = byName('meta.interpolation.fastc');
    assert.equal(hole.begin, '\\{');
    assert.ok(hole.patterns.some(p => p.include === '#interpolation-braces'));
    const inner = grammar.repository['interpolation-braces'];
    assert.equal(inner.begin, '\\{');
    assert.equal(inner.end, '\\}');
});

test('a lone closing brace is an error and a string ends at its line', () => {
    const lone = byName('invalid.illegal.brace.fastc');
    assert.equal(lone.match, '\\}');
    assert.equal(str.patterns[str.patterns.length - 1], lone, 'tried last, after `}}`');
    assert.match(str.end, /\$/);
    assert.match(byName('meta.interpolation.fastc').end, /\$/);
});
