const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const {resolveCompiler} = require('../compiler');
const {column} = require('../diagnostics');

test('compiler discovery prefers debug, then release, then PATH', () => {
    const root = path.resolve('workspace');
    const debug = path.join(root, 'target', 'debug', 'fastc');
    const release = path.join(root, 'target', 'release', 'fastc');
    assert.equal(resolveCompiler('auto', root, 'linux', () => true), debug);
    assert.equal(resolveCompiler('auto', root, 'linux', p => p === release), release);
    assert.equal(resolveCompiler('auto', root, 'linux', () => false), 'fastc');
});
test('explicit compiler paths override discovery', () => {
    const root = path.resolve('workspace');
    assert.equal(resolveCompiler('./bin/fastc', root), path.join(root, 'bin', 'fastc'));
    assert.equal(resolveCompiler('../fastc', root), path.resolve(root, '../fastc'));
    assert.equal(resolveCompiler('custom-fastc', root), 'custom-fastc');
});
test('Windows discovery uses executable suffix', () => {
    const root = path.resolve('workspace');
    assert.equal(resolveCompiler('auto', root, 'win32', () => true), path.join(root, 'target', 'debug', 'fastc.exe'));
});
test('diagnostic columns convert Unicode code points to UTF-16', () => {
    assert.equal(column('a😀b', 1), 0);
    assert.equal(column('a😀b', 3), 3);
    assert.equal(column('a😀b', 100), 4);
});
test('extension manifests and syntax contributions parse', () => {
    const manifest = require('../package.json');
    assert.equal(manifest.capabilities.untrustedWorkspaces.supported, false);
    const grammar = require('../syntaxes/fastc.tmLanguage.json');
    const control = grammar.repository.code.patterns.find(p => p.name === 'keyword.control.fastc');
    assert.match('do', new RegExp(control.match));
    const snippets = require('../snippets/fastc.json');
    assert.ok(Object.values(snippets).some(s => s.prefix === 'fnexpr'));
});
