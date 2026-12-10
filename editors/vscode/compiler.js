const fs = require('fs');
const path = require('path');

function resolveCompiler(configured, root, platform = process.platform, exists = fs.existsSync) {
    if (configured && configured !== 'auto') {
        return root && /^(?:\.\.?)[\\/]/.test(configured) ? path.resolve(root, configured) : configured;
    }
    if (root) {
        const name = platform === 'win32' ? 'fastc.exe' : 'fastc';
        for (const profile of ['debug', 'release']) {
            const candidate = path.join(root, 'target', profile, name);
            if (exists(candidate)) return candidate;
        }
    }
    return 'fastc';
}

function compilerFor(vscode, uri) {
    const root = vscode.workspace.getWorkspaceFolder(uri)?.uri.fsPath;
    return resolveCompiler(vscode.workspace.getConfiguration('fastc', uri).get('compilerPath', 'auto'), root);
}
module.exports = {resolveCompiler, compilerFor};
