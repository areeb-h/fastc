// The grammar and the bundled themes set no font styles (docs/next-batches.md
// B3.6): italic, bold or "hand-drawn" code comes from the user's color theme
// and editor font, as the README says, never from this extension's grammar.
// The grammar only names scopes; a bundled theme gives them colors.
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const here = path.join(__dirname, '..');
const read = file => fs.readFileSync(path.join(here, file), 'utf8');

test('grammar and bundled themes set no fontStyle', () => {
    const files = ['syntaxes/fastc.tmLanguage.json',
        ...fs.readdirSync(path.join(here, 'themes')).map(f => `themes/${f}`)];
    for (const file of files) {
        JSON.parse(read(file));
        assert.doesNotMatch(read(file), /fontStyle/, file);
    }
});

test('README says where italic code comes from', () => {
    assert.match(read('README.md'), /italic[^.]*theme and font/i);
});
