const test = require('node:test');
const assert = require('node:assert/strict');
const grammar = require('../syntaxes/fastc.tmLanguage.json');
const capabilities = require('../../../docs/capabilities-v1.json');

test('byte literals highlight one ASCII character or escape, and are experimental', () => {
    const rule = grammar.repository.strings.patterns.find(p => p.name === 'constant.character.byte.fastc');
    const regex = new RegExp(rule.match);
    for (const ok of ["'a'", "'{'", "'\"'", "'\\n'", "'\\0'", "'\\\\'", "'\\''", "'\\x7f'"]) {
        assert.equal(regex.exec(`c == ${ok} and`)[0], ok, ok);
    }
    assert.equal(regex.exec("'\\n'")[1], '\\n');
    for (const bad of ["''", "'ab'", "'\\q'", "'\\x7'"]) {
        assert.equal(regex.test(bad), false, bad);
    }
    assert.equal(capabilities.features.byte_literals, 'experimental');
});
