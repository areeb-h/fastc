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
    assert.equal(capabilities.features.grouped_imports, 'supported');
    assert.equal(capabilities.commands['check-modules'].status, 'experimental');
});
test('extern blocks highlight and have a snippet', () => {
    const declarations = grammar.repository.code.patterns.find(p => p.match && p.match.includes('extern'));
    const types = grammar.repository.code.patterns.find(p => p.match && p.match.includes('cstr'));
    for (const word of ['extern', 'link']) assert.ok(new RegExp(declarations.match).test(word));
    for (const word of ['cstr', 'c_int', 'size_t', 'c_double']) assert.ok(new RegExp(types.match).test(word));
    assert.ok(snippets['C functions'].body[0].startsWith('extern "'));
    assert.ok(snippets['C handle'].body[0].includes(' = ptr ') && snippets['C handle'].body[0].includes(' drop '));
    const handle = grammar.repository.code.patterns.find(p => p.match && p.match.includes('(drop)'));
    const handleMatch = new RegExp(handle.match).exec('    type Db = ptr sqlite3 drop sqlite3_close');
    assert.equal(handleMatch[1], 'ptr');
    assert.equal(handleMatch[2], 'drop');
    assert.ok(new RegExp(handle.match).test('    type Fd = c_int drop close'));
    assert.equal(new RegExp(handle.match).test('type Point(x: int)'), false);
    assert.equal(capabilities.features.c_interop, 'in_progress');
});
test('import aliases and module constants highlight (ADR 0116)', () => {
    const patterns = grammar.repository.code.patterns;
    const whole = new RegExp(patterns.find(p => p.comment && p.comment.startsWith('Import aliases (ADR 0116)')).match);
    const list = new RegExp(patterns.find(p => p.comment && p.comment.startsWith('`as` inside an import list')).match);
    const m = whole.exec('import modlib.inner.boxes as inner');
    assert.equal(m[1], 'import');
    assert.equal(m[2], 'as');
    assert.equal(whole.test('import modlib.boxes'), false);
    assert.equal(list.exec('import geo.shapes.{area as shape_area, Shape}')[1], 'as');
    assert.equal(list.exec('import std.{json, math as m}')[1], 'as');
    assert.equal(list.test('transaction db as tx {'), false);
    const constant = new RegExp(patterns.find(p => p.match && p.match.includes('(?<=: )out')).match);
    for (const line of ['const LIMIT = 64', 'export const BASES = "ACGT"']) assert.ok(constant.test(line));
    assert.equal(constant.test('constant = 3'), false);
    for (const name of ['module_constants', 'import_aliases', 'typed_lambda_parameters']) {
        assert.equal(capabilities.features[name], 'experimental');
    }
});
