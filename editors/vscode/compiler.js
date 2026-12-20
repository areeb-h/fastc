const fs = require('fs');
const os = require('os');
const path = require('path');

// `auto`: the workspace's debug build, then its release build, then
// `fastc` on PATH, then ~/.local/bin/fastc, where scripts/install.sh puts
// it: VS Code started from a desktop menu often has a PATH without
// ~/.local/bin, though the installer's shell has it.
function resolveCompiler(configured, root, platform = process.platform, exists = fs.existsSync,
    envPath = process.env.PATH || '', home = os.homedir()) {
    if (configured && configured !== 'auto') {
        return root && /^(?:\.\.?)[\\/]/.test(configured) ? path.resolve(root, configured) : configured;
    }
    const win = platform === 'win32';
    const name = win ? 'fastc.exe' : 'fastc';
    const join = win ? path.win32.join : path.posix.join;
    if (root) {
        for (const profile of ['debug', 'release']) {
            const candidate = path.join(root, 'target', profile, name);
            if (exists(candidate)) return candidate;
        }
    }
    const onPath = envPath.split(win ? ';' : ':').some(dir => dir && exists(join(dir, name)));
    if (!onPath && !win && home) {
        const local = path.posix.join(home, '.local', 'bin', 'fastc');
        if (exists(local)) return local;
    }
    return 'fastc';
}

function compilerFor(vscode, uri) {
    const root = vscode.workspace.getWorkspaceFolder(uri)?.uri.fsPath;
    return resolveCompiler(vscode.workspace.getConfiguration('fastc', uri).get('compilerPath', 'auto'), root);
}
module.exports = {resolveCompiler, compilerFor};
