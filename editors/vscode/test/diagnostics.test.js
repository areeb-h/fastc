const test = require('node:test');
const assert = require('node:assert/strict');
const {column} = require('../diagnostics');
test('compiler scalar columns convert to UTF-16', () => {
    assert.equal(column('é🙂x', 3), 3);
    assert.equal(column('é🙂x', 1), 0);
    assert.equal(column('é🙂x', 99), 4);
});
