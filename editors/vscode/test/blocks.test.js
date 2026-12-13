const test = require('node:test');
const assert = require('node:assert/strict');
const grammar = require('../syntaxes/fastc.tmLanguage.json');
const capabilities = require('../../../docs/capabilities-v1.json');

// Owned blocks (ADR 0067 O6) add no syntax: `Block`, `memory.alloc` and
// `memory.free` are ordinary names, so the grammar has no rule for them.
test('owned blocks need no grammar of their own and are experimental', () => {
    const text = JSON.stringify(grammar);
    for (const name of ['Block', 'memory', 'alloc', 'to_array']) {
        assert.equal(new RegExp(`\\b${name}\\b`).test(text), false, `the grammar names ${name}`);
    }
    assert.equal(capabilities.features.owned_blocks, 'experimental');
    assert.equal(capabilities.std_modules.memory, 'experimental');
});
