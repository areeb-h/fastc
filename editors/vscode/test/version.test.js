// The extension's version follows Fastc's releases (docs/next-batches.md
// B3.3): every Fastc version is shipped with an extension version of its
// own. The newest released section of CHANGELOG.md must be
// `## X.Y.Z (with Fastc A.B.C)`, where X.Y.Z is package.json's version and
// A.B.C the workspace version in Cargo.toml. Bumping Cargo.toml for a
// release therefore fails this test until package.json's version is bumped
// and the extension's changelog has a section for that release. The
// release workflow runs it before packaging the .vsix.
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const here = path.join(__dirname, '..');
const read = file => fs.readFileSync(path.join(here, file), 'utf8');

function cargoVersion(toml) {
    const section = toml.split(/^\[workspace\.package\]\s*$/m)[1];
    assert.ok(section, 'Cargo.toml has a [workspace.package] section');
    const m = section.split(/^\[/m)[0].match(/^version\s*=\s*"([^"]+)"/m);
    assert.ok(m, 'Cargo.toml [workspace.package] has a version');
    return m[1];
}

function released(changelog) {
    const m = changelog.match(/^## (\d+\.\d+\.\d+) \(with Fastc (\d+\.\d+\.\d+[^)]*)\)\s*$/m);
    assert.ok(m, 'CHANGELOG.md has a `## X.Y.Z (with Fastc A.B.C)` section');
    return {extension: m[1], fastc: m[2]};
}

test('package.json version matches the newest changelog section', () => {
    const version = JSON.parse(read('package.json')).version;
    const top = released(read('CHANGELOG.md'));
    assert.equal(top.extension, version,
        `package.json is ${version}, but CHANGELOG.md's newest release is ${top.extension}`);
});

test('the newest extension release names the current Fastc version', () => {
    const fastc = cargoVersion(fs.readFileSync(path.join(here, '..', '..', 'Cargo.toml'), 'utf8'));
    const version = JSON.parse(read('package.json')).version;
    const top = released(read('CHANGELOG.md'));
    assert.equal(top.fastc, fastc,
        `Fastc is ${fastc}, but the extension's newest release (${top.extension}) is for Fastc ${top.fastc}: ` +
        `bump editors/vscode/package.json's version past ${version} and add ` +
        `\`## NEW (with Fastc ${fastc})\` to editors/vscode/CHANGELOG.md`);
});

test('README installs the packaged version', () => {
    const version = JSON.parse(read('package.json')).version;
    assert.match(read('README.md'), new RegExp(`fastc-language-${version.replace(/\./g, '\\.')}\\.vsix`));
});

test('the rule reads Cargo.toml and the changelog as written', () => {
    assert.equal(cargoVersion('[workspace]\nmembers = []\n\n[workspace.package]\nversion = "0.2.11"\nedition = "2021"\n'), '0.2.11');
    assert.deepEqual(released('# x\n\n## Unreleased\n\n## 0.14.0 (with Fastc 0.2.11)\n\n## 0.13.0 (with Fastc 0.2.10)\n'),
        {extension: '0.14.0', fastc: '0.2.11'});
    assert.throws(() => released('## Unreleased\n'));
});
